// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Device ownership and command ordering. Decoding and preloading run off the UI thread.
use super::source::{Progress, Shared, Started, TrackSource};
use super::*;
use rodio::{
    ChannelCount, Decoder, DeviceSinkBuilder, Player, SampleRate, Source,
    source::UniformSourceIterator,
};
use std::sync::{Arc, Mutex};

type PreparedSource = TrackSource<
    UniformSourceIterator<rodio::source::Amplify<Decoder<std::io::BufReader<std::fs::File>>>>,
>;

fn open_source(
    track: NextTrack,
    start: Duration,
    emit_started: bool,
    target_channels: ChannelCount,
    target_rate: SampleRate,
    shared: Shared,
) -> anyhow::Result<(PreparedSource, Option<Duration>)> {
    let mut decoder = Decoder::try_from(std::fs::File::open(&track.path)?)?;
    let duration = decoder.total_duration();
    if start > Duration::ZERO {
        decoder.try_seek(start)?;
    }
    let gain = safe_gain(track.gain);
    let uniform = UniformSourceIterator::new(decoder.amplify(gain), target_channels, target_rate);
    Ok((
        TrackSource::with_options(uniform, track, shared, start, duration, emit_started),
        duration,
    ))
}

pub(super) fn run(rx: Receiver<AudioCommand>, tx: Sender<AudioEvent>) {
    let mut device = None;
    let mut player: Option<Player> = None;
    let mut queue: Option<Arc<rodio::queue::SourcesQueueInput>> = None;
    let mut generation = 0;
    let mut volume = 0.7;
    let mut fade = 1.;
    let mut speed = 1.;
    let mut awaiting_end = false;
    let mut active_token = 0;
    let mut active_track: Option<NextTrack> = None;
    let mut prepared_next: Option<NextTrack> = None;
    let effects = Arc::new(Mutex::new(effects::Effects::default()));
    let open_files: super::source::OpenFiles = Default::default();
    let mut progress = Arc::new(Progress::default());
    let (started_tx, started_rx) = mpsc::channel::<Started>();
    let (device_tx, device_rx) = mpsc::channel::<String>();
    loop {
        while let Ok(event) = started_rx.try_recv() {
            if event.generation == generation && awaiting_end {
                active_token = event.track.token;
                active_track = Some(event.track.clone());
                if prepared_next
                    .as_ref()
                    .is_some_and(|next| next.token == event.track.token)
                {
                    prepared_next = None;
                }
                if active_token != 0 {
                    let _ = tx.send(AudioEvent::Advanced {
                        generation,
                        track: event.track,
                        duration: event.duration,
                    });
                }
            }
        }
        while let Ok(message) = device_rx.try_recv() {
            let was_active = player.is_some() || awaiting_end;
            if let Some(p) = player.take() {
                p.stop();
            }
            queue = None;
            device = None;
            awaiting_end = false;
            active_track = None;
            prepared_next = None;
            if was_active {
                let _ = tx.send(AudioEvent::Error {
                    generation,
                    message: format!("Audio device error: {message}. Press Play to reconnect."),
                    fatal: true,
                });
            }
        }
        let command = if player.is_some() {
            rx.recv_timeout(Duration::from_millis(30))
        } else if device.is_some() {
            rx.recv_timeout(Duration::from_millis(250))
        } else {
            rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        };
        match command {
            Ok(AudioCommand::Load {
                song_id,
                path,
                generation: next,
                start,
                gain,
            }) => {
                generation = next;
                awaiting_end = false;
                active_token = 0;
                active_track = None;
                prepared_next = None;
                queue = None;
                if let Some(p) = player.take() {
                    p.stop();
                }
                progress = Arc::new(Progress::default());
                progress.store(0, start);
                let track = NextTrack {
                    song_id,
                    path: path.clone(),
                    gain,
                    token: 0,
                };
                let result = (|| -> anyhow::Result<_> {
                    if device.is_none() {
                        let errors = device_tx.clone();
                        device = Some(
                            DeviceSinkBuilder::from_default_device()?
                                .with_error_callback(move |error| {
                                    let _ = errors.send(error.to_string());
                                })
                                .open_sink_or_fallback()?,
                        );
                    }
                    let dev = device.as_ref().unwrap();
                    let cfg = dev.config();
                    let (source, duration) = open_source(
                        track.clone(),
                        start,
                        true,
                        cfg.channel_count(),
                        cfg.sample_rate(),
                        Shared {
                            open_files: open_files.clone(),
                            generation,
                            progress: progress.clone(),
                            effects: effects.clone(),
                            started: started_tx.clone(),
                        },
                    )?;
                    let (input, output) = rodio::queue::queue(false);
                    input.append(source);
                    let p = Player::connect_new(dev.mixer());
                    p.pause();
                    p.set_volume(volume * fade);
                    p.set_speed(speed);
                    p.append(output);
                    p.play();
                    Ok((p, input, duration))
                })();
                match result {
                    Ok((p, input, duration)) => {
                        player = Some(p);
                        queue = Some(input);
                        active_track = Some(track);
                        awaiting_end = true;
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
            Ok(AudioCommand::PrepareNext {
                generation: expected,
                track,
            }) if expected == generation => {
                prepared_next = track.clone();
                if let (Some(input), Some(dev)) = (&queue, &device) {
                    input.clear();
                    if let Some(track) = track
                        && awaiting_end
                    {
                        let cfg = dev.config();
                        match open_source(
                            track,
                            Duration::ZERO,
                            true,
                            cfg.channel_count(),
                            cfg.sample_rate(),
                            Shared {
                                open_files: open_files.clone(),
                                generation,
                                progress: progress.clone(),
                                effects: effects.clone(),
                                started: started_tx.clone(),
                            },
                        ) {
                            Ok((source, _)) => input.append(source),
                            Err(e) => {
                                prepared_next = None;
                                let _ = tx.send(AudioEvent::Error {
                                    generation,
                                    message: format!("Next track could not be preloaded: {e:#}"),
                                    fatal: false,
                                });
                            }
                        }
                    }
                }
            }
            Ok(AudioCommand::PrepareNext { .. }) => {}
            Ok(AudioCommand::Effects(value)) => {
                *effects.lock().unwrap() = value.sanitized();
            }
            Ok(AudioCommand::Speed(value)) => {
                speed = if value.is_finite() {
                    value.clamp(0.5, 2.)
                } else {
                    1.
                };
                if let Some(p) = &player {
                    p.set_speed(speed);
                }
            }
            Ok(AudioCommand::Pause) => {
                if let Some(p) = &player {
                    p.pause();
                }
            }
            Ok(AudioCommand::Resume) => {
                if let Some(p) = &player {
                    p.play();
                }
            }
            Ok(AudioCommand::Volume(value)) => {
                volume = if value.is_finite() {
                    value.clamp(0., 1.)
                } else {
                    0.7
                };
                if let Some(p) = &player {
                    p.set_volume(volume * fade);
                }
            }
            Ok(AudioCommand::Fade(value)) => {
                fade = if value.is_finite() {
                    value.clamp(0., 1.)
                } else {
                    1.
                };
                if let Some(p) = &player {
                    p.set_volume(volume * fade);
                }
            }
            Ok(AudioCommand::Seek(position)) => {
                // Seek directly on a fresh decoder on the worker thread instead of blocking on
                // rodio::Player::try_seek (which can deadlock at EOF/device-disconnect, fails on
                // an Empty queue before the first sample, and scales position by Speed).
                if let (Some(dev), Some(old_p), Some(track)) = (&device, &player, &active_track)
                    && awaiting_end
                {
                    let was_paused = old_p.is_paused();
                    let next_progress = Arc::new(Progress::default());
                    next_progress.store(active_token, position);
                    let cfg = dev.config();
                    match open_source(
                        track.clone(),
                        position,
                        false,
                        cfg.channel_count(),
                        cfg.sample_rate(),
                        Shared {
                            open_files: open_files.clone(),
                            generation,
                            progress: next_progress.clone(),
                            effects: effects.clone(),
                            started: started_tx.clone(),
                        },
                    ) {
                        Ok((source, _)) => {
                            let (input, output) = rodio::queue::queue(false);
                            input.append(source);
                            if let Some(next) = prepared_next.clone() {
                                match open_source(
                                    next,
                                    Duration::ZERO,
                                    true,
                                    cfg.channel_count(),
                                    cfg.sample_rate(),
                                    Shared {
                                        open_files: open_files.clone(),
                                        generation,
                                        progress: next_progress.clone(),
                                        effects: effects.clone(),
                                        started: started_tx.clone(),
                                    },
                                ) {
                                    Ok((preloaded, _)) => input.append(preloaded),
                                    Err(e) => {
                                        prepared_next = None;
                                        let _ = tx.send(AudioEvent::Error {
                                            generation,
                                            message: format!(
                                                "Next track could not be preloaded: {e:#}"
                                            ),
                                            fatal: false,
                                        });
                                    }
                                }
                            }
                            let p = Player::connect_new(dev.mixer());
                            p.pause();
                            p.set_volume(volume * fade);
                            p.set_speed(speed);
                            p.append(output);
                            if !was_paused {
                                p.play();
                            }
                            if let Some(old) = player.replace(p) {
                                old.stop();
                            }
                            queue = Some(input);
                            progress = next_progress;
                            let _ = tx.send(AudioEvent::Position {
                                generation,
                                position,
                                paused: was_paused,
                            });
                        }
                        Err(e) => {
                            let _ = tx.send(AudioEvent::Error {
                                generation,
                                message: format!("Seek failed: {e:#}"),
                                fatal: false,
                            });
                        }
                    }
                }
            }
            Ok(AudioCommand::ReleaseForEdit { path, ack }) => {
                // Sources own leases until their decoders drop, including a source currently
                // crossing from the preload queue into the mixer on the audio thread.
                let open = open_files.lock().unwrap().contains_key(&path);
                if open {
                    if let Some(p) = player.take() {
                        p.stop();
                    }
                    queue = None;
                    device = None;
                    awaiting_end = false;
                    active_track = None;
                    prepared_next = None;
                }
                let _ = tx.send(AudioEvent::EditReady {
                    generation,
                    released: open,
                });
                let _ = ack.send(());
            }
            Ok(AudioCommand::Release(ack)) => {
                if let Some(p) = player.take() {
                    p.stop();
                }
                queue = None;
                device = None;
                awaiting_end = false;
                active_track = None;
                prepared_next = None;
                let _ = ack.send(());
            }
            Ok(AudioCommand::Stop) => {
                if let Some(p) = player.take() {
                    p.stop();
                }
                queue = None;
                awaiting_end = false;
                active_track = None;
                prepared_next = None;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if let Some(p) = &player {
            // Drain boundary events before position/end, including boundaries consumed during a command.
            while let Ok(event) = started_rx.try_recv() {
                if event.generation == generation && awaiting_end {
                    active_token = event.track.token;
                    active_track = Some(event.track.clone());
                    if prepared_next
                        .as_ref()
                        .is_some_and(|next| next.token == event.track.token)
                    {
                        prepared_next = None;
                    }
                    if active_token != 0 {
                        let _ = tx.send(AudioEvent::Advanced {
                            generation,
                            track: event.track,
                            duration: event.duration,
                        });
                    }
                }
            }
            if awaiting_end && p.empty() {
                awaiting_end = false;
                player = None;
                queue = None;
                active_track = None;
                prepared_next = None;
                if tx.send(AudioEvent::Finished { generation }).is_err() {
                    break;
                }
            } else if let Some((token, position)) = progress.load()
                && token == active_token
                && tx
                    .send(AudioEvent::Position {
                        generation,
                        position,
                        paused: p.is_paused(),
                    })
                    .is_err()
            {
                break;
            }
        }
    }
}
fn safe_gain(gain: f32) -> f32 {
    if gain.is_finite() {
        gain.clamp(0., 4.)
    } else {
        1.
    }
}
