// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Dedicated audiophile audio worker thread:
//! - UniversalDecoder (Symphonia 0.6 + Opus + WavPack + APE + DSD + CUE segments)
//! - Rubato windowed-sinc resampling (bypassed when rate & channels match natively)
//! - 64-bit DSP processor (Graphic/Parametric EQ, BS2B Crossfeed, Soft Limiter, Bit-Perfect Bypass)
//! - Direct cpal / Windows WASAPI Exclusive output with native sample-rate switching & gapless transitions

use super::{
    decoder::{AudioStreamInfo, UniversalDecoder},
    effects::{Effects, Processor},
    output::{AudioOutput, OutputMode},
    resampler::{ResamplerQuality, SincResampler, remix_channels},
    *,
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// How long nothing plays before the device may rest. Short pauses resume without waking it.
const REST_AFTER: Duration = Duration::from_secs(3);

struct ActiveTrack {
    track: NextTrack,
    decoder: UniversalDecoder,
    duration: Option<Duration>,
    resampler: Option<SincResampler>,
    played_output_frames: u64,
    base_offset: Duration,
    eof_reached: bool,
}

impl ActiveTrack {
    fn open(
        track: NextTrack,
        start: Duration,
        output_rate: u32,
        output_channels: u16,
        speed: f32,
        quality: ResamplerQuality,
    ) -> anyhow::Result<Self> {
        let mut decoder =
            UniversalDecoder::open_segment(&track.path, track.segment_start, track.segment_end)?;
        let duration = decoder.total_duration();
        if start > Duration::ZERO {
            decoder.seek(start)?;
        }
        let src_rate = decoder.sample_rate();
        let needs_resampler = src_rate != output_rate || (speed - 1.0).abs() > 1e-4;
        let resampler = if needs_resampler {
            Some(SincResampler::new(
                output_channels as usize,
                src_rate,
                output_rate,
                speed,
                quality,
            )?)
        } else {
            None
        };
        Ok(Self {
            track,
            decoder,
            duration,
            resampler,
            played_output_frames: 0,
            base_offset: start,
            eof_reached: false,
        })
    }

    fn rebuild_resampler(
        &mut self,
        output_rate: u32,
        output_channels: u16,
        speed: f32,
        quality: ResamplerQuality,
    ) {
        let src_rate = self.decoder.sample_rate();
        let needs = src_rate != output_rate || (speed - 1.0).abs() > 1e-4;
        if needs {
            self.resampler = SincResampler::new(
                output_channels as usize,
                src_rate,
                output_rate,
                speed,
                quality,
            )
            .ok();
        } else {
            self.resampler = None;
        }
    }

    fn info(&self) -> &AudioStreamInfo {
        self.decoder.info()
    }
}

struct PreparedNext {
    track: NextTrack,
    decoder: UniversalDecoder,
    duration: Option<Duration>,
}

fn safe_gain(gain: f32) -> f32 {
    if gain.is_finite() && gain > 0. {
        gain.clamp(0.001, 4.)
    } else {
        1.
    }
}

fn same_audio_path(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

fn build_signal_path(
    active: &ActiveTrack,
    output: &AudioOutput,
    effects: &Effects,
    processor: &Processor,
    volume: f32,
    speed: f32,
    resampler_quality: ResamplerQuality,
) -> SignalPath {
    let info = active.info();
    let resampled = active.resampler.is_some();
    let resampler_label = if resampled {
        let src_k = info.sample_rate as f64 / 1000.0;
        let dst_k = output.info.sample_rate as f64 / 1000.0;
        if (speed - 1.0).abs() > 1e-4 {
            Some(format!(
                "{} ({src_k:.1} → {dst_k:.1} kHz · {speed:.2}×)",
                resampler_quality.short_label()
            ))
        } else {
            Some(format!(
                "{} ({src_k:.1} → {dst_k:.1} kHz)",
                resampler_quality.short_label()
            ))
        }
    } else {
        None
    };

    let mut dsp_stages = effects.active_stages();
    if info.is_dsd {
        dsp_stages.insert(
            0,
            format!(
                "64-bit FIR DSD→PCM ({:.1} kHz)",
                info.sample_rate as f64 / 1000.0
            ),
        );
    }
    let unity_vol = (volume - 1.0).abs() < 0.005;
    let unity_rg = (active.track.gain - 1.0).abs() < 1e-4;
    let same_ch = info.channels == output.info.channels;
    let bit_perfect = !info.is_dsd
        && !resampled
        && same_ch
        && unity_rg
        && unity_vol
        && effects.is_bit_perfect_bypass()
        && output.info.exclusive_active;

    SignalPath {
        source_codec: info.codec.clone(),
        source_sample_rate: info.sample_rate,
        source_bit_depth: info.bit_depth,
        source_channels: info.channels,
        source_bitrate_kbps: info.bitrate_kbps,
        is_dsd: info.is_dsd,
        dsd_rate: info.dsd_rate,
        replay_gain_db: active.track.replay_gain_db,
        dsp_stages,
        resampler: resampler_label,
        output_device: output.info.device_name.clone(),
        output_mode: output.info.mode_label.clone(),
        output_sample_rate: output.info.sample_rate,
        output_channels: output.info.channels,
        output_bit_depth: output.info.bit_depth,
        bit_perfect,
        exclusive: output.info.exclusive_active,
        clipped_samples: processor.clipped_samples(),
    }
}

pub(super) fn run(rx: Receiver<AudioCommand>, tx: Sender<AudioEvent>) {
    let mut output: Option<AudioOutput> = None;
    let mut active: Option<ActiveTrack> = None;
    let mut prepared: Option<PreparedNext> = None;
    let mut generation = 0u64;
    let mut volume = 0.7f32;
    let mut fade = 1.0f32;
    let mut speed = 1.0f32;
    let mut effects = Effects::default();
    let mut processor = Processor::new(2, 48_000, effects.clone());
    let mut preferred_device: Option<String> = None;
    let mut output_mode = OutputMode::Shared;
    let mut resampler_quality = ResamplerQuality::High;
    let (device_tx, device_rx) = mpsc::channel::<String>();

    let mut raw_buf = Vec::with_capacity(8192);
    let mut remixed_buf = Vec::with_capacity(8192);
    let mut out_chunk = Vec::with_capacity(8192);
    let mut last_pos_emit = Instant::now();
    let mut last_clip_sent = 0u64;

    let ensure_output = |output: &mut Option<AudioOutput>,
                         preferred_device: Option<&str>,
                         output_mode: OutputMode,
                         desired_rate: u32,
                         desired_ch: u16,
                         device_tx: &Sender<String>|
     -> anyhow::Result<()> {
        let need_reopen = match output {
            None => true,
            Some(existing) => {
                let want_exclusive = output_mode == OutputMode::Exclusive;
                let device_mismatch = preferred_device
                    .filter(|s| !s.trim().is_empty())
                    .is_some_and(|wanted| existing.info.device_name != wanted);
                let rate_mismatch = want_exclusive && existing.info.sample_rate != desired_rate;
                let mode_mismatch = want_exclusive != existing.info.exclusive_active
                    && !(want_exclusive && existing.info.mode_label.contains("Fallback"));
                device_mismatch || rate_mismatch || mode_mismatch
            }
        };
        if need_reopen {
            *output = None;
            let opened = AudioOutput::open(
                preferred_device,
                output_mode,
                desired_rate,
                desired_ch,
                device_tx.clone(),
            )?;
            *output = Some(opened);
        }
        Ok(())
    };

    let mut silent_since: Option<Instant> = None;

    loop {
        // Handle OS audio stream disconnect/error notifications.
        while let Ok(message) = device_rx.try_recv() {
            let was_active = active.is_some();
            active = None;
            prepared = None;
            output = None;
            if was_active {
                let _ = tx.send(AudioEvent::Error {
                    generation,
                    message: format!("Audio device error: {message}. Press Play to reconnect."),
                    fatal: true,
                });
            }
        }

        let is_playing = active.is_some() && output.as_ref().is_some_and(|o| !o.ring.is_paused());
        // The output holds about 200 ms, so topping it up every 20 ms leaves plenty of room.
        let timeout = if is_playing {
            Duration::from_millis(20)
        } else if active.is_some() {
            Duration::from_millis(250)
        } else {
            // Nothing plays, and a command wakes this at once.
            Duration::from_secs(1)
        };

        let command = match rx.recv_timeout(timeout) {
            Ok(cmd) => Some(cmd),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };

        if let Some(cmd) = command {
            match cmd {
                AudioCommand::Load {
                    song_id,
                    path,
                    generation: next_gen,
                    start,
                    gain,
                    replay_gain_db,
                    segment_start,
                    segment_end,
                } => {
                    generation = next_gen;
                    active = None;
                    prepared = None;
                    processor.reset_filters();
                    processor.reset_clip_counter();
                    last_clip_sent = 0;

                    let track = NextTrack {
                        song_id,
                        path: path.clone(),
                        gain: safe_gain(gain),
                        replay_gain_db,
                        segment_start,
                        segment_end,
                        token: 0,
                    };

                    let load_res = (|| -> anyhow::Result<ActiveTrack> {
                        // Probe source rate/channels first so Exclusive mode can match native DAC rate.
                        let probe_info =
                            super::decoder::probe_audio_info(&path).unwrap_or(AudioStreamInfo {
                                sample_rate: 44_100,
                                channels: 2,
                                ..Default::default()
                            });
                        ensure_output(
                            &mut output,
                            preferred_device.as_deref(),
                            output_mode,
                            probe_info.sample_rate.max(44_100),
                            probe_info.channels.clamp(1, 2),
                            &device_tx,
                        )?;
                        let out = output.as_ref().unwrap();
                        out.ring.clear();
                        out.ring.set_paused(false);
                        let _ = out.ring.take_played_frames();
                        processor.set_format(out.info.channels as usize, out.info.sample_rate);
                        ActiveTrack::open(
                            track,
                            start,
                            out.info.sample_rate,
                            out.info.channels,
                            speed,
                            resampler_quality,
                        )
                    })();

                    match load_res {
                        Ok(loaded) => {
                            let duration = loaded.duration;
                            let sp = build_signal_path(
                                &loaded,
                                output.as_ref().unwrap(),
                                &effects,
                                &processor,
                                volume,
                                speed,
                                resampler_quality,
                            );
                            active = Some(loaded);
                            if tx
                                .send(AudioEvent::Loaded {
                                    song_id,
                                    generation,
                                    duration,
                                })
                                .is_err()
                            {
                                break;
                            }
                            let _ = tx.send(AudioEvent::SignalPath(sp));
                        }
                        Err(e) => {
                            let _ = tx.send(AudioEvent::Error {
                                generation,
                                message: format!("Cannot play {}: {e:#}", path.display()),
                                fatal: true,
                            });
                        }
                    }
                }
                AudioCommand::PrepareNext {
                    generation: expected,
                    track,
                } if expected == generation => {
                    prepared = None;
                    if let Some(mut next_track) = track {
                        next_track.gain = safe_gain(next_track.gain);
                        match UniversalDecoder::open_segment(
                            &next_track.path,
                            next_track.segment_start,
                            next_track.segment_end,
                        ) {
                            Ok(decoder) => {
                                let duration = decoder.total_duration();
                                prepared = Some(PreparedNext {
                                    track: next_track,
                                    decoder,
                                    duration,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(AudioEvent::Error {
                                    generation,
                                    message: format!("Next track could not be preloaded: {e:#}"),
                                    fatal: false,
                                });
                            }
                        }
                    }
                }
                AudioCommand::PrepareNext { .. } => {}
                AudioCommand::Effects(next_fx) => {
                    effects = next_fx.sanitized();
                    processor.update(effects.clone());
                    if let (Some(act), Some(out)) = (&active, &output) {
                        let _ = tx.send(AudioEvent::SignalPath(build_signal_path(
                            act,
                            out,
                            &effects,
                            &processor,
                            volume,
                            speed,
                            resampler_quality,
                        )));
                    }
                }
                AudioCommand::OutputConfig {
                    device,
                    mode,
                    resampler,
                } => {
                    let device_changed = preferred_device != device;
                    let mode_changed = output_mode != mode;
                    let quality_changed = resampler_quality != resampler;
                    preferred_device = device;
                    output_mode = mode;
                    resampler_quality = resampler;
                    if (device_changed || mode_changed || quality_changed)
                        && let Some(act) = active.as_mut()
                    {
                        let was_paused = output.as_ref().is_some_and(|o| o.ring.is_paused());
                        if device_changed || mode_changed {
                            output = None;
                            let info = act.info().clone();
                            if ensure_output(
                                &mut output,
                                preferred_device.as_deref(),
                                output_mode,
                                info.sample_rate.max(44_100),
                                info.channels.clamp(1, 2),
                                &device_tx,
                            )
                            .is_ok()
                            {
                                let out = output.as_ref().unwrap();
                                out.ring.set_paused(was_paused);
                                processor
                                    .set_format(out.info.channels as usize, out.info.sample_rate);
                                act.rebuild_resampler(
                                    out.info.sample_rate,
                                    out.info.channels,
                                    speed,
                                    resampler_quality,
                                );
                                let _ = tx.send(AudioEvent::SignalPath(build_signal_path(
                                    act,
                                    out,
                                    &effects,
                                    &processor,
                                    volume,
                                    speed,
                                    resampler_quality,
                                )));
                            }
                        } else if let Some(out) = &output {
                            act.rebuild_resampler(
                                out.info.sample_rate,
                                out.info.channels,
                                speed,
                                resampler_quality,
                            );
                            let _ = tx.send(AudioEvent::SignalPath(build_signal_path(
                                act,
                                out,
                                &effects,
                                &processor,
                                volume,
                                speed,
                                resampler_quality,
                            )));
                        }
                    } else if device_changed || mode_changed {
                        output = None;
                    }
                }
                AudioCommand::Speed(value) => {
                    speed = if value.is_finite() {
                        value.clamp(0.5, 2.0)
                    } else {
                        1.0
                    };
                    if let (Some(act), Some(out)) = (&mut active, &output) {
                        if let Some(r) = &mut act.resampler {
                            if (speed - 1.0).abs() < 1e-4
                                && act.decoder.sample_rate() == out.info.sample_rate
                            {
                                act.resampler = None;
                            } else {
                                r.set_speed(speed);
                            }
                        } else if (speed - 1.0).abs() > 1e-4 {
                            act.rebuild_resampler(
                                out.info.sample_rate,
                                out.info.channels,
                                speed,
                                resampler_quality,
                            );
                        }
                        let _ = tx.send(AudioEvent::SignalPath(build_signal_path(
                            act,
                            out,
                            &effects,
                            &processor,
                            volume,
                            speed,
                            resampler_quality,
                        )));
                    }
                }
                AudioCommand::Pause => {
                    if let Some(out) = &output {
                        out.ring.set_paused(true);
                    }
                }
                AudioCommand::Resume => {
                    if let Some(out) = &output {
                        out.ring.set_paused(false);
                    }
                }
                AudioCommand::Seek(target) => {
                    if let (Some(act), Some(out)) = (&mut active, &output) {
                        match act.decoder.seek(target) {
                            Ok(()) => {
                                out.ring.clear();
                                let _ = out.ring.take_played_frames();
                                processor.reset_filters();
                                if let Some(r) = &mut act.resampler {
                                    r.reset();
                                }
                                act.base_offset = target;
                                act.played_output_frames = 0;
                                act.eof_reached = false;
                                let _ = tx.send(AudioEvent::Position {
                                    generation,
                                    position: target,
                                    paused: out.ring.is_paused(),
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(AudioEvent::Error {
                                    generation,
                                    message: format!("Cannot seek this track: {e:#}"),
                                    fatal: false,
                                });
                            }
                        }
                    }
                }
                AudioCommand::Volume(v) => {
                    volume = if v.is_finite() { v.clamp(0., 1.) } else { 0.7 };
                    if let (Some(act), Some(out)) = (&active, &output) {
                        let _ = tx.send(AudioEvent::SignalPath(build_signal_path(
                            act,
                            out,
                            &effects,
                            &processor,
                            volume,
                            speed,
                            resampler_quality,
                        )));
                    }
                }
                AudioCommand::Fade(v) => {
                    fade = if v.is_finite() { v.clamp(0., 1.) } else { 1. };
                }
                AudioCommand::Stop => {
                    active = None;
                    prepared = None;
                    if let Some(out) = &output {
                        out.ring.clear();
                        out.ring.set_paused(true);
                    }
                }
                AudioCommand::Release(ack) => {
                    active = None;
                    prepared = None;
                    output = None;
                    let _ = ack.send(());
                }
                AudioCommand::ReleaseForEdit { path, ack } => {
                    let affects_active = active
                        .as_ref()
                        .is_some_and(|a| same_audio_path(&a.track.path, &path));
                    let affects_prepared = prepared
                        .as_ref()
                        .is_some_and(|p| same_audio_path(&p.track.path, &path));
                    let mut released = false;
                    if affects_active {
                        active = None;
                        prepared = None;
                        if let Some(out) = &output {
                            out.ring.clear();
                            out.ring.set_paused(true);
                        }
                        released = true;
                    } else if affects_prepared {
                        prepared = None;
                    }
                    let _ = ack.send(());
                    let _ = tx.send(AudioEvent::EditReady {
                        generation,
                        released,
                    });
                }
            }
        }

        if let Some(out) = &mut output {
            if active.is_some() && !out.ring.is_paused() {
                silent_since = None;
                out.set_resting(false);
            } else if silent_since.get_or_insert_with(Instant::now).elapsed() >= REST_AFTER {
                out.set_resting(true);
            }
        }

        // Pump decoded audio into the output ring buffer.
        if let (Some(act), Some(out)) = (&mut active, &mut output) {
            let played_delta = out.ring.take_played_frames();
            if played_delta > 0 {
                act.played_output_frames = act.played_output_frames.saturating_add(played_delta);
            }

            if !out.ring.is_paused() {
                let out_ch = out.info.channels as usize;
                let out_rate = out.info.sample_rate;
                let src_ch = act.decoder.channels() as usize;
                let combined_gain = act.track.gain * volume * fade;

                while out.ring.free_samples() >= 2048 * out_ch && !act.eof_reached {
                    out_chunk.clear();
                    if let Some(resampler) = &mut act.resampler {
                        while !resampler.has_output() {
                            let n = act.decoder.read_samples(&mut raw_buf, 2048 * src_ch);
                            if n == 0 {
                                let _ = resampler.finish();
                                if !resampler.has_output() {
                                    act.eof_reached = true;
                                }
                                break;
                            }
                            remix_channels(&raw_buf[..n], src_ch, out_ch, &mut remixed_buf);
                            resampler.push_input(&remixed_buf);
                            if resampler.process_available().is_err() {
                                act.eof_reached = true;
                                break;
                            }
                        }
                        while out_chunk.len() < 2048 * out_ch {
                            if let Some(s) = resampler.pop_sample() {
                                out_chunk.push(s);
                            } else {
                                break;
                            }
                        }
                    } else {
                        let n = act.decoder.read_samples(&mut raw_buf, 2048 * src_ch);
                        if n == 0 {
                            act.eof_reached = true;
                        } else {
                            remix_channels(&raw_buf[..n], src_ch, out_ch, &mut out_chunk);
                        }
                    }

                    if !out_chunk.is_empty() {
                        processor.process_interleaved(&mut out_chunk, combined_gain);
                        out.ring.push(&out_chunk);
                    }
                }

                // Gapless transition or track end when decoder hit EOF.
                if act.eof_reached {
                    if let Some(next_prep) = prepared.take() {
                        let next_rate = next_prep.decoder.sample_rate();
                        let next_ch = next_prep.decoder.channels().clamp(1, 2);
                        let need_rate_switch = output_mode == OutputMode::Exclusive
                            && next_rate != out.info.sample_rate;
                        if !need_rate_switch {
                            // True sample-accurate gapless transition on the same stream!
                            let next_track = next_prep.track.clone();
                            let next_dur = next_prep.duration;
                            let needs_r = next_rate != out_rate || (speed - 1.0).abs() > 1e-4;
                            let next_resampler = if needs_r {
                                SincResampler::new(
                                    out_ch,
                                    next_rate,
                                    out_rate,
                                    speed,
                                    resampler_quality,
                                )
                                .ok()
                            } else {
                                None
                            };
                            *act = ActiveTrack {
                                track: next_prep.track,
                                decoder: next_prep.decoder,
                                duration: next_dur,
                                resampler: next_resampler,
                                played_output_frames: 0,
                                base_offset: Duration::ZERO,
                                eof_reached: false,
                            };
                            processor.reset_clip_counter();
                            last_clip_sent = 0;
                            let _ = tx.send(AudioEvent::Advanced {
                                generation,
                                track: next_track,
                                duration: next_dur,
                            });
                            let _ = tx.send(AudioEvent::SignalPath(build_signal_path(
                                act,
                                out,
                                &effects,
                                &processor,
                                volume,
                                speed,
                                resampler_quality,
                            )));
                        } else if out.ring.buffered_samples() == 0 {
                            // Exclusive mode DAC sample-rate switch at track boundary once buffer drains.
                            let next_track = next_prep.track.clone();
                            let next_dur = next_prep.duration;
                            if ensure_output(
                                &mut output,
                                preferred_device.as_deref(),
                                output_mode,
                                next_rate,
                                next_ch,
                                &device_tx,
                            )
                            .is_ok()
                            {
                                let new_out = output.as_ref().unwrap();
                                processor.set_format(
                                    new_out.info.channels as usize,
                                    new_out.info.sample_rate,
                                );
                                processor.reset_filters();
                                processor.reset_clip_counter();
                                last_clip_sent = 0;
                                let needs_r = next_rate != new_out.info.sample_rate
                                    || (speed - 1.0).abs() > 1e-4;
                                let next_resampler = if needs_r {
                                    SincResampler::new(
                                        new_out.info.channels as usize,
                                        next_rate,
                                        new_out.info.sample_rate,
                                        speed,
                                        resampler_quality,
                                    )
                                    .ok()
                                } else {
                                    None
                                };
                                active = Some(ActiveTrack {
                                    track: next_prep.track,
                                    decoder: next_prep.decoder,
                                    duration: next_dur,
                                    resampler: next_resampler,
                                    played_output_frames: 0,
                                    base_offset: Duration::ZERO,
                                    eof_reached: false,
                                });
                                let _ = tx.send(AudioEvent::Advanced {
                                    generation,
                                    track: next_track,
                                    duration: next_dur,
                                });
                                if let (Some(a), Some(o)) = (&active, &output) {
                                    let _ = tx.send(AudioEvent::SignalPath(build_signal_path(
                                        a,
                                        o,
                                        &effects,
                                        &processor,
                                        volume,
                                        speed,
                                        resampler_quality,
                                    )));
                                }
                                continue;
                            }
                        } else {
                            // Put prepared back until ring buffer drains for rate switch.
                            prepared = Some(next_prep);
                        }
                    } else if out.ring.buffered_samples() == 0 {
                        active = None;
                        let _ = tx.send(AudioEvent::Finished { generation });
                        continue;
                    }
                }
            }

            // Periodic position + clip count updates (~25 Hz).
            if last_pos_emit.elapsed() >= Duration::from_millis(40)
                && let (Some(act), Some(out)) = (&active, &output)
            {
                last_pos_emit = Instant::now();
                let elapsed = Duration::from_secs_f64(
                    (act.played_output_frames as f64 * speed as f64)
                        / (out.info.sample_rate.max(1) as f64),
                );
                let mut position = act.base_offset.saturating_add(elapsed);
                if let Some(dur) = act.duration {
                    position = position.min(dur);
                }
                let _ = tx.send(AudioEvent::Position {
                    generation,
                    position,
                    paused: out.ring.is_paused(),
                });
                let clips = processor.clipped_samples();
                if clips != last_clip_sent {
                    last_clip_sent = clips;
                    let _ = tx.send(AudioEvent::SignalPath(build_signal_path(
                        act,
                        out,
                        &effects,
                        &processor,
                        volume,
                        speed,
                        resampler_quality,
                    )));
                }
            }
        }
    }
}
