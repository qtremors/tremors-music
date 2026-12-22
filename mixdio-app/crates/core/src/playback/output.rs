// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Cross-platform audio output device enumeration and low-latency stream backend:
//! - In-app output device selection (Windows WASAPI / Linux ALSA & PipeWire via `cpal`)
//! - Shared mode and Exclusive / Bit-Perfect native sample-rate mode
//! - Windows native WASAPI Exclusive event-driven output (`#[cfg(windows)]`)

use anyhow::{Context, Result, anyhow};
use cpal::{
    SampleFormat, Stream, StreamConfig, SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::Sender,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputMode {
    #[default]
    Shared,
    Exclusive,
}

impl OutputMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Shared => "Shared (OS Mixer)",
            Self::Exclusive => "Exclusive / Direct Rate",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputDeviceInfo {
    pub name: String,
    pub is_default: bool,
    pub min_rate: u32,
    pub max_rate: u32,
    pub max_channels: u16,
}

impl OutputDeviceInfo {
    /// Readable capability summary. Software outputs such as PulseAudio report sentinel limits
    /// because they convert anything, so those read as flexible instead of as huge numbers.
    pub fn summary(&self) -> String {
        const LOWEST_REAL_RATE: u32 = 4_000;
        const HIGHEST_REAL_RATE: u32 = 1_536_000;
        const MOST_REAL_CHANNELS: u16 = 64;
        let rates = if self.max_rate > HIGHEST_REAL_RATE {
            "Any sample rate".to_owned()
        } else if self.min_rate < LOWEST_REAL_RATE {
            format!("Up to {:.1} kHz", f64::from(self.max_rate) / 1000.)
        } else if self.min_rate == self.max_rate {
            format!("{:.1} kHz", f64::from(self.max_rate) / 1000.)
        } else {
            format!(
                "{:.1} – {:.1} kHz",
                f64::from(self.min_rate) / 1000.,
                f64::from(self.max_rate) / 1000.
            )
        };
        if self.max_channels > MOST_REAL_CHANNELS {
            rates
        } else {
            format!("{rates} · up to {} ch", self.max_channels)
        }
    }
}

/// ALSA lists conversion plugins and a silent sink beside real outputs. They are not places music
/// can usefully play to.
fn is_utility_device(driver: Option<&str>) -> bool {
    driver.is_some_and(|id| {
        matches!(
            id.split(':').next().unwrap_or_default(),
            "null"
                | "lavrate"
                | "samplerate"
                | "speexrate"
                | "speex"
                | "upmix"
                | "vdownmix"
                | "oss"
                | "usbstream"
        )
    })
}

/// Enumerate all available local audio output devices.
pub fn list_output_devices() -> Vec<OutputDeviceInfo> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|d| d.description().ok().map(|desc| desc.name().to_owned()));
    let mut out: Vec<OutputDeviceInfo> = Vec::new();
    let Ok(devices) = host.output_devices() else {
        return out;
    };
    for dev in devices {
        let Ok(desc) = dev.description() else {
            continue;
        };
        let name = desc.name().to_owned();
        // Devices are chosen by name and the first match wins, so later duplicates are unreachable.
        if is_utility_device(desc.driver()) || out.iter().any(|known| known.name == name) {
            continue;
        }
        let is_default = default_name.as_deref() == Some(name.as_str());
        let mut min_rate = u32::MAX;
        let mut max_rate = 0u32;
        let mut max_channels = 2u16;
        if let Ok(configs) = dev.supported_output_configs() {
            for c in configs {
                min_rate = min_rate.min(c.min_sample_rate());
                max_rate = max_rate.max(c.max_sample_rate());
                max_channels = max_channels.max(c.channels());
            }
        }
        if min_rate == u32::MAX {
            if let Ok(def) = dev.default_output_config() {
                min_rate = def.sample_rate();
                max_rate = def.sample_rate();
                max_channels = def.channels();
            } else {
                min_rate = 44_100;
                max_rate = 48_000;
            }
        }
        out.push(OutputDeviceInfo {
            name,
            is_default,
            min_rate,
            max_rate,
            max_channels,
        });
    }
    out.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

pub struct RingQueue {
    samples: Mutex<VecDeque<f32>>,
    paused: AtomicBool,
    played_frames: AtomicU64,
    channels: u16,
    capacity_samples: usize,
}

impl RingQueue {
    pub fn new(channels: u16, sample_rate: u32) -> Self {
        // ~200 ms playback buffer for glitch-free decoding while staying responsive to seeks/EQ.
        let capacity_samples = ((sample_rate as usize) * (channels as usize) / 5).max(8192);
        Self {
            samples: Mutex::new(VecDeque::with_capacity(capacity_samples)),
            paused: AtomicBool::new(false),
            played_frames: AtomicU64::new(0),
            channels: channels.max(1),
            capacity_samples,
        }
    }

    pub fn push(&self, data: &[f32]) -> usize {
        let mut q = self.samples.lock().unwrap();
        let avail = self.capacity_samples.saturating_sub(q.len());
        let n = avail.min(data.len());
        q.extend(&data[..n]);
        n
    }

    pub fn buffered_samples(&self) -> usize {
        self.samples.lock().unwrap().len()
    }

    pub fn free_samples(&self) -> usize {
        self.capacity_samples
            .saturating_sub(self.samples.lock().unwrap().len())
    }

    pub fn clear(&self) {
        self.samples.lock().unwrap().clear();
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn take_played_frames(&self) -> u64 {
        self.played_frames.swap(0, Ordering::Relaxed)
    }

    fn pull_f32(&self, out: &mut [f32]) {
        if self.paused.load(Ordering::Relaxed) {
            out.fill(0.0);
            return;
        }
        let mut q = self.samples.lock().unwrap();
        let mut pulled = 0usize;
        for dst in out.iter_mut() {
            if let Some(s) = q.pop_front() {
                *dst = s;
                pulled += 1;
            } else {
                *dst = 0.0;
            }
        }
        if pulled > 0 {
            self.played_frames
                .fetch_add((pulled / self.channels as usize) as u64, Ordering::Relaxed);
        }
    }
}

#[derive(Clone, Debug)]
pub struct ActiveOutputInfo {
    pub device_name: String,
    pub mode_label: String,
    pub exclusive_active: bool,
    pub sample_rate: u32,
    pub channels: u16,
    pub bit_depth: u8,
}

enum StreamHandle {
    #[allow(dead_code)]
    Cpal(Stream),
    #[cfg(windows)]
    WasapiExclusive {
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    },
}

impl Drop for StreamHandle {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Self::WasapiExclusive { stop, thread } = self {
            stop.store(true, Ordering::Relaxed);
            if let Some(handle) = thread.take() {
                let _ = handle.join();
            }
        }
    }
}

pub struct AudioOutput {
    _stream: StreamHandle,
    pub ring: Arc<RingQueue>,
    pub info: ActiveOutputInfo,
}

impl AudioOutput {
    pub fn open(
        preferred_device: Option<&str>,
        mode: OutputMode,
        desired_rate: u32,
        desired_channels: u16,
        errors: Sender<String>,
    ) -> Result<Self> {
        #[cfg(windows)]
        if mode == OutputMode::Exclusive {
            if let Ok(output) = open_wasapi_exclusive(
                preferred_device,
                desired_rate,
                desired_channels,
                errors.clone(),
            ) {
                return Ok(output);
            }
        }

        open_cpal(
            preferred_device,
            mode,
            desired_rate,
            desired_channels,
            errors,
        )
    }
}

fn find_cpal_device(preferred_device: Option<&str>) -> Result<(cpal::Device, String)> {
    let host = cpal::default_host();
    if let Some(wanted) = preferred_device.filter(|s| !s.trim().is_empty())
        && let Ok(devices) = host.output_devices()
    {
        for dev in devices {
            if let Ok(desc) = dev.description()
                && desc.name() == wanted
            {
                return Ok((dev, wanted.to_owned()));
            }
        }
    }
    let dev = host
        .default_output_device()
        .context("No audio output device available")?;
    let name = dev
        .description()
        .map(|d| d.name().to_owned())
        .unwrap_or_else(|_| "System Default".into());
    Ok((dev, name))
}

fn select_cpal_config(
    device: &cpal::Device,
    mode: OutputMode,
    desired_rate: u32,
    desired_channels: u16,
) -> Result<(SupportedStreamConfig, bool)> {
    let default_cfg = device
        .default_output_config()
        .context("Audio device has no default output configuration")?;

    if mode == OutputMode::Exclusive
        && let Ok(ranges) = device.supported_output_configs()
    {
        let mut best: Option<SupportedStreamConfig> = None;
        for range in ranges {
            if range.min_sample_rate() <= desired_rate
                && range.max_sample_rate() >= desired_rate
                && range.channels() == desired_channels
            {
                let candidate = range.with_sample_rate(desired_rate);
                let better = match &best {
                    None => true,
                    Some(prev) => {
                        format_rank(candidate.sample_format()) > format_rank(prev.sample_format())
                    }
                };
                if better {
                    best = Some(candidate);
                }
            }
        }
        if let Some(matched) = best {
            return Ok((matched, true));
        }
    }
    Ok((default_cfg, false))
}

fn format_rank(fmt: SampleFormat) -> u8 {
    match fmt {
        SampleFormat::F32 => 5,
        SampleFormat::I32 => 4,
        SampleFormat::I24 => 3,
        SampleFormat::I16 => 2,
        _ => 1,
    }
}

fn format_bits(fmt: SampleFormat) -> u8 {
    match fmt {
        SampleFormat::F32 | SampleFormat::I32 | SampleFormat::U32 => 32,
        SampleFormat::I24 | SampleFormat::U24 => 24,
        SampleFormat::I16 | SampleFormat::U16 => 16,
        SampleFormat::I8 | SampleFormat::U8 => 8,
        _ => 32,
    }
}

fn open_cpal(
    preferred_device: Option<&str>,
    mode: OutputMode,
    desired_rate: u32,
    desired_channels: u16,
    errors: Sender<String>,
) -> Result<AudioOutput> {
    let (device, device_name) = find_cpal_device(preferred_device)?;
    let (supported, direct_rate) =
        select_cpal_config(&device, mode, desired_rate, desired_channels)?;
    let sample_rate = supported.sample_rate();
    let channels = supported.channels();
    let sample_format = supported.sample_format();
    let bit_depth = format_bits(sample_format);
    let config: StreamConfig = supported.into();
    let ring = Arc::new(RingQueue::new(channels, sample_rate));
    let pull_ring = ring.clone();
    let err_tx = errors;
    let err_fn = move |err: cpal::StreamError| {
        let _ = err_tx.send(err.to_string());
    };

    let stream = match sample_format {
        SampleFormat::F32 => device.build_output_stream(
            &config,
            move |data: &mut [f32], _| pull_ring.pull_f32(data),
            err_fn,
            None,
        )?,
        SampleFormat::I32 => device.build_output_stream(
            &config,
            move |data: &mut [i32], _| {
                let mut tmp = [0.0f32; 512];
                for chunk in data.chunks_mut(tmp.len()) {
                    let slice = &mut tmp[..chunk.len()];
                    pull_ring.pull_f32(slice);
                    for (dst, &s) in chunk.iter_mut().zip(slice.iter()) {
                        *dst = (s.clamp(-1.0, 1.0) * i32::MAX as f32) as i32;
                    }
                }
            },
            err_fn,
            None,
        )?,
        SampleFormat::I16 => device.build_output_stream(
            &config,
            move |data: &mut [i16], _| {
                let mut tmp = [0.0f32; 512];
                for chunk in data.chunks_mut(tmp.len()) {
                    let slice = &mut tmp[..chunk.len()];
                    pull_ring.pull_f32(slice);
                    for (dst, &s) in chunk.iter_mut().zip(slice.iter()) {
                        *dst = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                    }
                }
            },
            err_fn,
            None,
        )?,
        other => {
            return Err(anyhow!("Unsupported audio output sample format: {other:?}"));
        }
    };
    stream.play()?;

    let mode_label = if mode == OutputMode::Exclusive && direct_rate {
        "Direct Native Rate".into()
    } else if mode == OutputMode::Exclusive {
        "Shared (Fallback)".into()
    } else {
        "Shared (OS Mixer)".into()
    };

    Ok(AudioOutput {
        _stream: StreamHandle::Cpal(stream),
        ring,
        info: ActiveOutputInfo {
            device_name,
            mode_label,
            exclusive_active: mode == OutputMode::Exclusive && direct_rate,
            sample_rate,
            channels,
            bit_depth,
        },
    })
}

#[cfg(windows)]
fn open_wasapi_exclusive(
    preferred_device: Option<&str>,
    desired_rate: u32,
    desired_channels: u16,
    errors: Sender<String>,
) -> Result<AudioOutput> {
    use wasapi::{
        DeviceEnumerator, Direction, SampleType, ShareMode, StreamMode, WaveFormat, initialize_mta,
    };

    let _ = initialize_mta();
    let enumerator = DeviceEnumerator::new().map_err(|e| anyhow!("WASAPI init: {e:?}"))?;
    let device = if let Some(wanted) = preferred_device.filter(|s| !s.trim().is_empty()) {
        let mut found = None;
        if let Ok(collection) = enumerator.get_device_collection(&Direction::Render) {
            for dev in (&collection).into_iter().flatten() {
                if dev.get_friendlyname().ok().as_deref() == Some(wanted) {
                    found = Some(dev);
                    break;
                }
            }
        }
        match found {
            Some(d) => d,
            None => enumerator
                .get_default_device(&Direction::Render)
                .map_err(|e| anyhow!("WASAPI default device: {e:?}"))?,
        }
    } else {
        enumerator
            .get_default_device(&Direction::Render)
            .map_err(|e| anyhow!("WASAPI default device: {e:?}"))?
    };

    let device_name = device
        .get_friendlyname()
        .unwrap_or_else(|_| "WASAPI Output".into());
    let mut client = device
        .get_iaudioclient()
        .map_err(|e| anyhow!("WASAPI client: {e:?}"))?;

    // Prefer 32-bit int -> 24-bit int -> 16-bit int at exact native source sample rate.
    let candidates: [(usize, usize, SampleType, u8); 3] = [
        (32, 32, SampleType::Int, 32),
        (24, 32, SampleType::Int, 24),
        (16, 16, SampleType::Int, 16),
    ];
    let mut chosen = None;
    for (valid_bits, store_bits, sample_type, display_bits) in candidates {
        let fmt = WaveFormat::new(
            store_bits,
            valid_bits,
            &sample_type,
            desired_rate as usize,
            desired_channels as usize,
            None,
        );
        if client.is_supported_exclusive_with_quirks(&fmt).is_ok() {
            chosen = Some((fmt, store_bits, display_bits));
            break;
        }
    }
    let (wave_format, store_bits, bit_depth) =
        chosen.context("DAC refused WASAPI Exclusive at native rate")?;
    let (_, min_period) = client
        .get_device_period()
        .map_err(|e| anyhow!("WASAPI period: {e:?}"))?;
    let stream_mode = StreamMode::EventsExclusive {
        period_hns: min_period,
    };
    client
        .initialize_client(&wave_format, &Direction::Render, &stream_mode)
        .map_err(|e| anyhow!("WASAPI exclusive initialize failed: {e:?}"))?;
    let event = client
        .set_get_eventhandle()
        .map_err(|e| anyhow!("WASAPI event handle: {e:?}"))?;
    let render = client
        .get_audiorenderclient()
        .map_err(|e| anyhow!("WASAPI render client: {e:?}"))?;
    let buffer_frames = client
        .get_bufferframecount()
        .map_err(|e| anyhow!("WASAPI buffer count: {e:?}"))? as usize;

    let ring = Arc::new(RingQueue::new(desired_channels, desired_rate));
    let pull_ring = ring.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();
    let ch = desired_channels as usize;

    client
        .start_stream()
        .map_err(|e| anyhow!("WASAPI start stream: {e:?}"))?;

    let thread = std::thread::Builder::new()
        .name("mixdio-wasapi-excl".into())
        .spawn(move || {
            let _ = initialize_mta();
            let mut f32_buf = vec![0.0f32; buffer_frames * ch];
            let mut byte_buf = vec![0u8; buffer_frames * ch * (store_bits / 8)];
            while !stop_flag.load(Ordering::Relaxed) {
                if event.wait_for_event(200).is_err() {
                    continue;
                }
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                pull_ring.pull_f32(&mut f32_buf);
                byte_buf.clear();
                match store_bits {
                    32 => {
                        for &s in &f32_buf {
                            let v = (s.clamp(-1.0, 1.0) * i32::MAX as f32) as i32;
                            byte_buf.extend_from_slice(&v.to_le_bytes());
                        }
                    }
                    16 => {
                        for &s in &f32_buf {
                            let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                            byte_buf.extend_from_slice(&v.to_le_bytes());
                        }
                    }
                    _ => {}
                }
                if let Err(e) = render.write_to_device(buffer_frames, &byte_buf, None) {
                    let _ = errors.send(format!("WASAPI Exclusive write error: {e:?}"));
                    break;
                }
            }
            let _ = client.stop_stream();
        })
        .context("Cannot spawn WASAPI exclusive thread")?;

    Ok(AudioOutput {
        _stream: StreamHandle::WasapiExclusive {
            stop,
            thread: Some(thread),
        },
        ring,
        info: ActiveOutputInfo {
            device_name,
            mode_label: "WASAPI Exclusive".into(),
            exclusive_active: true,
            sample_rate: desired_rate,
            channels: desired_channels,
            bit_depth,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(min_rate: u32, max_rate: u32, max_channels: u16) -> OutputDeviceInfo {
        OutputDeviceInfo {
            name: "Device".into(),
            is_default: false,
            min_rate,
            max_rate,
            max_channels,
        }
    }

    #[test]
    fn summaries_never_show_sentinel_limits() {
        assert_eq!(
            device(44_100, 192_000, 2).summary(),
            "44.1 – 192.0 kHz · up to 2 ch"
        );
        assert_eq!(device(48_000, 48_000, 8).summary(), "48.0 kHz · up to 8 ch");
        assert_eq!(
            device(1, u32::MAX, 32).summary(),
            "Any sample rate · up to 32 ch"
        );
        assert_eq!(
            device(1, 384_000, 32).summary(),
            "Up to 384.0 kHz · up to 32 ch"
        );
        assert_eq!(device(4_000, u32::MAX, 10_000).summary(), "Any sample rate");
    }

    #[test]
    fn conversion_plugins_are_not_outputs() {
        for id in ["null", "samplerate", "usbstream:CARD=PCH"] {
            assert!(is_utility_device(Some(id)), "{id}");
        }
        for id in ["default", "pipewire", "hw:CARD=PCH,DEV=0", "jack"] {
            assert!(!is_utility_device(Some(id)), "{id}");
        }
        assert!(!is_utility_device(None));
    }
}
