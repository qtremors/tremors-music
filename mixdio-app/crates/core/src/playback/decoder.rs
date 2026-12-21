// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Universal pure-Rust audio decoder covering:
//! - Symphonia 0.6 (`FLAC`, `ALAC`, `WAV`, `AIFF`, `CAF`, `MP1/MP2/MP3`, `AAC/M4A/MP4`,
//!   `Ogg Vorbis`, `Matroska/WebM`, `PCM`, `ADPCM`)
//! - Pure-Rust Opus (`symphonia-opus`: `.opus`, `.ogg`, `.mka`, `.webm`)
//! - Pure-Rust WavPack (`symphonia-codec-wavpack`: `.wv`)
//! - Pure-Rust Monkey's Audio (`ape-decoder`: `.ape`)
//! - Pure-Rust DSD (`dsd`: `.dsf`, `.dff` via 64-bit Blackman-Harris FIR decimation)
//! - Sample-accurate CUE sheet segment bounds (`start` / `end`)

use super::dsd::{DsdDecoder, probe_dsd};
use anyhow::{Context, Result, anyhow};
use ape_decoder::ApeDecoder;
use std::{fs::File, io::BufReader, path::Path, sync::OnceLock, time::Duration};
use symphonia_codec_wavpack::{WavPackDecoder, WavPackReader};
use symphonia_core::{
    codecs::{
        audio::{AudioDecoder, AudioDecoderOptions},
        registry::CodecRegistry,
    },
    common::Tier,
    errors::Error as SymphoniaError,
    formats::{
        FormatOptions, FormatReader, SeekMode, SeekTo, TrackType, probe::Hint, probe::Probe,
    },
    io::MediaSourceStream,
    meta::MetadataOptions,
    units::Time,
};
use symphonia_opus::OpusDecoder;

/// Normalized audio stream metadata returned by probing or opening a track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioStreamInfo {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub bit_depth: Option<u8>,
    pub bitrate_kbps: Option<u32>,
    pub duration_secs: Option<f64>,
    pub is_dsd: bool,
    pub dsd_rate: Option<u32>,
}

fn global_probe() -> &'static Probe {
    static PROBE: OnceLock<Probe> = OnceLock::new();
    PROBE.get_or_init(|| {
        let mut probe = Probe::default();
        symphonia::default::register_enabled_formats(&mut probe);
        probe.register_format::<WavPackReader<'_>>();
        probe
    })
}

fn global_codecs() -> &'static CodecRegistry {
    static CODECS: OnceLock<CodecRegistry> = OnceLock::new();
    CODECS.get_or_init(|| {
        let mut registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut registry);
        registry.register_audio_decoder_at_tier::<OpusDecoder>(Tier::Fallback);
        registry.register_audio_decoder::<WavPackDecoder>();
        registry
    })
}

fn codec_display_name(ext: &str, symphonia_short: &str) -> String {
    let lower = symphonia_short.to_ascii_lowercase();
    if lower.contains("flac") {
        "FLAC".into()
    } else if lower.contains("alac") {
        "ALAC".into()
    } else if lower.contains("opus") {
        "OPUS".into()
    } else if lower.contains("vorbis") {
        "OGG".into()
    } else if lower.contains("wavpack") || ext == "wv" {
        "WV".into()
    } else if lower.contains("aac") {
        "AAC".into()
    } else if lower.contains("mp3") {
        "MP3".into()
    } else if lower.contains("mp2") {
        "MP2".into()
    } else if lower.contains("mp1") {
        "MP1".into()
    } else if lower.contains("pcm") || lower.contains("adpcm") {
        match ext {
            "aif" | "aiff" | "aifc" => "AIFF".into(),
            "caf" => "CAF".into(),
            _ => "WAV".into(),
        }
    } else if !ext.is_empty() {
        ext.to_ascii_uppercase()
    } else {
        symphonia_short.to_ascii_uppercase()
    }
}

fn ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

/// Probe technical audio properties of any supported file without decoding the entire file.
pub fn probe_audio_info(path: &Path) -> Result<AudioStreamInfo> {
    let ext = ext_lower(path);
    if matches!(ext.as_str(), "dsf" | "dff") {
        let info = probe_dsd(path)?;
        let bitrate = if info.duration_secs > 0.0 {
            Some(((info.dsd_rate as u64 * u64::from(info.channels)) / 1000) as u32)
        } else {
            None
        };
        return Ok(AudioStreamInfo {
            codec: info.dsd_label(),
            sample_rate: info.pcm_rate,
            channels: info.channels,
            bit_depth: Some(1),
            bitrate_kbps: bitrate,
            duration_secs: Some(info.duration_secs),
            is_dsd: true,
            dsd_rate: Some(info.dsd_rate),
        });
    }
    if ext == "ape" {
        let file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
        let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
        let ape = ApeDecoder::new(BufReader::new(file))
            .map_err(|e| anyhow!("Cannot read APE {}: {e}", path.display()))?;
        let info = ape.info();
        let duration = if info.sample_rate > 0 {
            Some(info.total_samples as f64 / info.sample_rate as f64)
        } else {
            None
        };
        let bitrate = duration
            .filter(|d| *d > 0.0)
            .map(|d| ((file_size as f64 * 8.0) / (d * 1000.0)) as u32);
        return Ok(AudioStreamInfo {
            codec: "APE".into(),
            sample_rate: info.sample_rate,
            channels: info.channels,
            bit_depth: Some(info.bits_per_sample as u8),
            bitrate_kbps: bitrate,
            duration_secs: duration,
            is_dsd: false,
            dsd_rate: None,
        });
    }

    let file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if !ext.is_empty() {
        hint.with_extension(&ext);
    }
    let format = global_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .with_context(|| format!("Unsupported audio format: {}", path.display()))?;
    let track = format
        .default_track(TrackType::Audio)
        .or_else(|| format.first_track(TrackType::Audio))
        .context("No audio track found")?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .context("Missing audio codec parameters")?;
    let codec_name = global_codecs()
        .get_audio_decoder(params.codec)
        .map(|d| codec_display_name(&ext, d.codec.info.short_name))
        .unwrap_or_else(|| codec_display_name(&ext, ""));
    let sample_rate = params.sample_rate.unwrap_or(44_100);
    let channels = params
        .channels
        .as_ref()
        .map(|c| c.count() as u16)
        .unwrap_or(2);
    let bit_depth = params
        .bits_per_sample
        .or(params.bits_per_coded_sample)
        .and_then(|b| u8::try_from(b).ok())
        .filter(|b| *b > 0);
    let duration_secs = track
        .num_frames
        .filter(|_| sample_rate > 0)
        .map(|frames| frames as f64 / sample_rate as f64)
        .or_else(|| {
            let tb = track.time_base?;
            let dur = track.duration?;
            tb.calc_duration(dur).map(|t| t.as_secs_f64())
        });
    let bitrate_kbps = duration_secs
        .filter(|d| *d > 0.0)
        .map(|d| ((file_size as f64 * 8.0) / (d * 1000.0)) as u32);
    Ok(AudioStreamInfo {
        codec: codec_name,
        sample_rate,
        channels,
        bit_depth,
        bitrate_kbps,
        duration_secs,
        is_dsd: false,
        dsd_rate: None,
    })
}

struct SymphoniaStream {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    sample_rate: u32,
    channels: u16,
    buf: Vec<f32>,
    pos: usize,
}

impl SymphoniaStream {
    fn open(path: &Path) -> Result<(Self, AudioStreamInfo)> {
        let ext = ext_lower(path);
        let file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
        let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if !ext.is_empty() {
            hint.with_extension(&ext);
        }
        let format = global_probe()
            .probe(
                &hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .with_context(|| format!("Cannot open audio format {}", path.display()))?;
        let track = format
            .default_track(TrackType::Audio)
            .or_else(|| format.first_track(TrackType::Audio))
            .context("No playable audio track")?;
        let track_id = track.id;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .context("Missing audio codec parameters")?
            .clone();
        let decoder = global_codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default().gapless(true))
            .with_context(|| format!("Unsupported audio codec in {}", path.display()))?;
        let codec_name = codec_display_name(&ext, decoder.codec_info().short_name);
        let sample_rate = params.sample_rate.unwrap_or(44_100);
        let channels = params
            .channels
            .as_ref()
            .map(|c| c.count() as u16)
            .unwrap_or(2);
        let bit_depth = params
            .bits_per_sample
            .or(params.bits_per_coded_sample)
            .and_then(|b| u8::try_from(b).ok())
            .filter(|b| *b > 0);
        let duration_secs = track
            .num_frames
            .filter(|_| sample_rate > 0)
            .map(|frames| frames as f64 / sample_rate as f64)
            .or_else(|| {
                let tb = track.time_base?;
                let dur = track.duration?;
                tb.calc_duration(dur).map(|t| t.as_secs_f64())
            });
        let bitrate_kbps = duration_secs
            .filter(|d| *d > 0.0)
            .map(|d| ((file_size as f64 * 8.0) / (d * 1000.0)) as u32);
        let mut stream = Self {
            format,
            decoder,
            track_id,
            sample_rate,
            channels,
            buf: Vec::new(),
            pos: 0,
        };
        // Prime the first packet so channels/sample_rate are verified on VBR/Opus/AAC headers.
        if stream.refill()? && !stream.buf.is_empty() {
            let decoded = stream.decoder.last_decoded();
            let spec = decoded.spec();
            if spec.rate() > 0 {
                stream.sample_rate = spec.rate();
            }
            if spec.channels().count() > 0 {
                stream.channels = spec.channels().count() as u16;
            }
        }
        let info = AudioStreamInfo {
            codec: codec_name,
            sample_rate: stream.sample_rate,
            channels: stream.channels,
            bit_depth,
            bitrate_kbps,
            duration_secs,
            is_dsd: false,
            dsd_rate: None,
        };
        Ok((stream, info))
    }

    fn refill(&mut self) -> Result<bool> {
        self.buf.clear();
        self.pos = 0;
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(false),
                Err(SymphoniaError::IoError(err))
                    if err.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    return Ok(false);
                }
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(err) => return Err(err.into()),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    if decoded.frames() == 0 {
                        continue;
                    }
                    decoded.copy_to_vec_interleaved(&mut self.buf);
                    return Ok(!self.buf.is_empty());
                }
                Err(SymphoniaError::DecodeError(_)) => continue,
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(err) => return Err(err.into()),
            }
        }
    }

    fn seek(&mut self, to: Duration) -> Result<()> {
        let time = Time::try_from_secs_f64(to.as_secs_f64()).unwrap_or_default();
        let seeked = self.format.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time,
                track_id: Some(self.track_id),
            },
        )?;
        self.decoder.reset();
        self.buf.clear();
        self.pos = 0;
        if seeked.required_ts > seeked.actual_ts {
            let ch = self.channels.max(1) as usize;
            let mut skip_frames = (seeked
                .required_ts
                .get()
                .saturating_sub(seeked.actual_ts.get())) as usize;
            while skip_frames > 0 && self.refill()? {
                let avail_frames = self.buf.len() / ch;
                if avail_frames <= skip_frames {
                    skip_frames -= avail_frames;
                    self.buf.clear();
                    self.pos = 0;
                } else {
                    self.pos = skip_frames * ch;
                    break;
                }
            }
        }
        Ok(())
    }

    fn next_sample(&mut self) -> Option<f32> {
        if self.pos >= self.buf.len() {
            match self.refill() {
                Ok(true) => {}
                _ => return None,
            }
        }
        let s = self.buf[self.pos];
        self.pos += 1;
        Some(s)
    }
}

struct ApeStream {
    decoder: ApeDecoder<BufReader<File>>,
    next_frame: u32,
    total_frames: u32,
    bits_per_sample: u16,
    channels: u16,
    sample_rate: u32,
    buf: Vec<f32>,
    pos: usize,
}

impl ApeStream {
    fn open(path: &Path) -> Result<(Self, AudioStreamInfo)> {
        let file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
        let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
        let decoder = ApeDecoder::new(BufReader::new(file))
            .map_err(|e| anyhow!("Cannot open APE {}: {e}", path.display()))?;
        let info = decoder.info().clone();
        let total_frames = decoder.total_frames();
        let duration = if info.sample_rate > 0 {
            Some(info.total_samples as f64 / info.sample_rate as f64)
        } else {
            None
        };
        let bitrate = duration
            .filter(|d| *d > 0.0)
            .map(|d| ((file_size as f64 * 8.0) / (d * 1000.0)) as u32);
        let stream_info = AudioStreamInfo {
            codec: "APE".into(),
            sample_rate: info.sample_rate,
            channels: info.channels,
            bit_depth: Some(info.bits_per_sample as u8),
            bitrate_kbps: bitrate,
            duration_secs: duration,
            is_dsd: false,
            dsd_rate: None,
        };
        Ok((
            Self {
                decoder,
                next_frame: 0,
                total_frames,
                bits_per_sample: info.bits_per_sample,
                channels: info.channels,
                sample_rate: info.sample_rate,
                buf: Vec::new(),
                pos: 0,
            },
            stream_info,
        ))
    }

    fn push_pcm_bytes(&mut self, bytes: &[u8]) {
        self.buf.clear();
        self.pos = 0;
        match self.bits_per_sample {
            8 => {
                self.buf.reserve(bytes.len());
                for &b in bytes {
                    self.buf.push((b as f32 - 128.0) / 128.0);
                }
            }
            16 => {
                self.buf.reserve(bytes.len() / 2);
                for chunk in bytes.as_chunks::<2>().0 {
                    let s = i16::from_le_bytes(*chunk);
                    self.buf.push(s as f32 / 32768.0);
                }
            }
            24 => {
                self.buf.reserve(bytes.len() / 3);
                for chunk in bytes.as_chunks::<3>().0 {
                    let raw =
                        (chunk[0] as i32) | ((chunk[1] as i32) << 8) | ((chunk[2] as i32) << 16);
                    let signed = (raw << 8) >> 8;
                    self.buf.push(signed as f32 / 8_388_608.0);
                }
            }
            32 => {
                self.buf.reserve(bytes.len() / 4);
                for chunk in bytes.as_chunks::<4>().0 {
                    let s = i32::from_le_bytes(*chunk);
                    self.buf.push(s as f32 / 2_147_483_648.0);
                }
            }
            _ => {}
        }
    }

    fn refill(&mut self) -> Result<bool> {
        if self.next_frame >= self.total_frames {
            return Ok(false);
        }
        let bytes = self
            .decoder
            .decode_frame(self.next_frame)
            .map_err(|e| anyhow!("APE decode error: {e}"))?;
        self.next_frame += 1;
        self.push_pcm_bytes(&bytes);
        Ok(!self.buf.is_empty())
    }

    fn seek(&mut self, to: Duration) -> Result<()> {
        let target_block = (to.as_secs_f64() * self.sample_rate as f64).round() as u64;
        let seeked = self
            .decoder
            .seek(target_block)
            .map_err(|e| anyhow!("APE seek error: {e}"))?;
        self.next_frame = seeked.frame_index;
        self.buf.clear();
        self.pos = 0;
        if seeked.skip_samples > 0 && self.refill()? {
            let skip = (seeked.skip_samples as usize) * (self.channels as usize);
            self.pos = skip.min(self.buf.len());
        }
        Ok(())
    }

    fn next_sample(&mut self) -> Option<f32> {
        if self.pos >= self.buf.len() {
            match self.refill() {
                Ok(true) => {}
                _ => return None,
            }
        }
        let s = self.buf[self.pos];
        self.pos += 1;
        Some(s)
    }
}

enum Backend {
    Symphonia(Box<SymphoniaStream>),
    Ape(Box<ApeStream>),
    Dsd(Box<DsdDecoder>),
}

/// Unified streaming audio decoder with optional CUE segment boundaries (`start`..`end`).
pub struct UniversalDecoder {
    backend: Backend,
    info: AudioStreamInfo,
    segment_start: Duration,
    segment_end: Option<Duration>,
    emitted_frames: u64,
    emitted_subframe: u16,
    max_segment_frames: Option<u64>,
}

impl UniversalDecoder {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_segment(path, Duration::ZERO, None)
    }

    pub fn open_segment(
        path: &Path,
        segment_start: Duration,
        segment_end: Option<Duration>,
    ) -> Result<Self> {
        let ext = ext_lower(path);
        let (mut backend, info) = if matches!(ext.as_str(), "dsf" | "dff") {
            let dec = DsdDecoder::open(path)?;
            let d = dec.info().clone();
            let bitrate = Some(((d.dsd_rate as u64 * u64::from(d.channels)) / 1000) as u32);
            let info = AudioStreamInfo {
                codec: d.dsd_label(),
                sample_rate: d.pcm_rate,
                channels: d.channels,
                bit_depth: Some(1),
                bitrate_kbps: bitrate,
                duration_secs: Some(d.duration_secs),
                is_dsd: true,
                dsd_rate: Some(d.dsd_rate),
            };
            (Backend::Dsd(Box::new(dec)), info)
        } else if ext == "ape" {
            let (ape, info) = ApeStream::open(path)?;
            (Backend::Ape(Box::new(ape)), info)
        } else {
            let (sym, info) = SymphoniaStream::open(path)?;
            (Backend::Symphonia(Box::new(sym)), info)
        };

        if segment_start > Duration::ZERO {
            match &mut backend {
                Backend::Symphonia(s) => s.seek(segment_start)?,
                Backend::Ape(a) => a.seek(segment_start)?,
                Backend::Dsd(d) => d.seek(segment_start)?,
            }
        }
        let max_segment_frames = segment_end.map(|end| {
            let seg = end.saturating_sub(segment_start);
            (seg.as_secs_f64() * info.sample_rate as f64).round() as u64
        });
        Ok(Self {
            backend,
            info,
            segment_start,
            segment_end,
            emitted_frames: 0,
            emitted_subframe: 0,
            max_segment_frames,
        })
    }

    pub fn info(&self) -> &AudioStreamInfo {
        &self.info
    }

    pub fn channels(&self) -> u16 {
        self.info.channels.max(1)
    }

    pub fn sample_rate(&self) -> u32 {
        self.info.sample_rate.max(1)
    }

    pub fn total_duration(&self) -> Option<Duration> {
        if let Some(end) = self.segment_end {
            return Some(end.saturating_sub(self.segment_start));
        }
        self.info
            .duration_secs
            .map(|d| Duration::from_secs_f64(d.max(0.0)).saturating_sub(self.segment_start))
    }

    pub fn seek(&mut self, relative: Duration) -> Result<()> {
        let clamped = if let Some(end) = self.segment_end {
            relative.min(end.saturating_sub(self.segment_start))
        } else {
            relative
        };
        let absolute = self.segment_start.saturating_add(clamped);
        match &mut self.backend {
            Backend::Symphonia(s) => s.seek(absolute)?,
            Backend::Ape(a) => a.seek(absolute)?,
            Backend::Dsd(d) => d.seek(absolute)?,
        }
        self.emitted_frames = (clamped.as_secs_f64() * self.info.sample_rate as f64).round() as u64;
        self.emitted_subframe = 0;
        Ok(())
    }

    pub fn position(&self) -> Duration {
        Duration::from_secs_f64(self.emitted_frames as f64 / self.sample_rate() as f64)
    }

    /// Fill `out` with up to `max_samples` interleaved `f32` samples. Returns count read.
    pub fn read_samples(&mut self, out: &mut Vec<f32>, max_samples: usize) -> usize {
        out.clear();
        let channels = self.channels();
        let aligned = (max_samples / channels as usize) * channels as usize;
        out.reserve(aligned);
        let mut count = 0;
        while count < aligned {
            if let Some(max_f) = self.max_segment_frames
                && self.emitted_frames >= max_f
                && self.emitted_subframe == 0
            {
                break;
            }
            let sample = match &mut self.backend {
                Backend::Symphonia(s) => s.next_sample(),
                Backend::Ape(a) => a.next_sample(),
                Backend::Dsd(d) => d.next_sample(),
            };
            let Some(sample) = sample else {
                break;
            };
            out.push(sample);
            count += 1;
            self.emitted_subframe += 1;
            if self.emitted_subframe >= channels {
                self.emitted_subframe = 0;
                self.emitted_frames += 1;
            }
        }
        count
    }
}

impl Iterator for UniversalDecoder {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let channels = self.channels();
        if let Some(max_f) = self.max_segment_frames
            && self.emitted_frames >= max_f
            && self.emitted_subframe == 0
        {
            return None;
        }
        let sample = match &mut self.backend {
            Backend::Symphonia(s) => s.next_sample(),
            Backend::Ape(a) => a.next_sample(),
            Backend::Dsd(d) => d.next_sample(),
        }?;
        self.emitted_subframe += 1;
        if self.emitted_subframe >= channels {
            self.emitted_subframe = 0;
            self.emitted_frames += 1;
        }
        Some(sample)
    }
}
