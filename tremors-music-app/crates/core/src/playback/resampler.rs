// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Audiophile-grade windowed-sinc resampling (Rubato) and channel routing.
//! Completely bypassed when source rate, channels, and playback speed match output.

use anyhow::{Context, Result};
use rubato::{
    Adjustable, Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters,
    SincInterpolationType, WindowFunction, audioadapter_buffers::direct::InterleavedSlice,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResamplerQuality {
    Fast,
    #[default]
    High,
    Ultra,
}

impl ResamplerQuality {
    pub const ALL: [Self; 3] = [Self::Fast, Self::High, Self::Ultra];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => "Fast Sinc (64-tap)",
            Self::High => "High Sinc (128-tap)",
            Self::Ultra => "Ultra Sinc (256-tap)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Fast => "Sinc Fast",
            Self::High => "Sinc High",
            Self::Ultra => "Sinc Ultra",
        }
    }

    fn sinc_params(self) -> SincInterpolationParameters {
        match self {
            Self::Fast => SincInterpolationParameters {
                sinc_len: 64,
                f_cutoff: Some(0.92),
                interpolation: SincInterpolationType::Linear,
                oversampling_factor: 128,
                window: WindowFunction::Blackman2,
            },
            Self::High => SincInterpolationParameters {
                sinc_len: 128,
                f_cutoff: Some(0.95),
                interpolation: SincInterpolationType::Cubic,
                oversampling_factor: 256,
                window: WindowFunction::BlackmanHarris2,
            },
            Self::Ultra => SincInterpolationParameters {
                sinc_len: 256,
                f_cutoff: Some(0.965),
                interpolation: SincInterpolationType::Cubic,
                oversampling_factor: 512,
                window: WindowFunction::BlackmanHarris2,
            },
        }
    }
}

/// Convert interleaved channel layout (`src_ch` -> `dst_ch`) without distorting stereo image.
pub fn remix_channels(input: &[f32], src_ch: usize, dst_ch: usize, out: &mut Vec<f32>) {
    out.clear();
    if src_ch == 0 || dst_ch == 0 {
        return;
    }
    if src_ch == dst_ch {
        out.extend_from_slice(input);
        return;
    }
    let frames = input.len() / src_ch;
    out.reserve(frames * dst_ch);
    for frame in input.chunks_exact(src_ch) {
        if src_ch == 1 && dst_ch == 2 {
            out.push(frame[0]);
            out.push(frame[0]);
        } else if src_ch >= 2 && dst_ch == 1 {
            out.push((frame[0] + frame[1]) * 0.5);
        } else if src_ch >= 6 && dst_ch == 2 {
            // Standard ITU-R BS.775 5.1/7.1 -> stereo fold-down.
            let inv_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
            let c = frame[2] * inv_sqrt2;
            let ls = frame[4] * inv_sqrt2;
            let rs = frame[5] * inv_sqrt2;
            let mut l = frame[0] + c + ls;
            let mut r = frame[1] + c + rs;
            if src_ch >= 8 {
                l += frame[6] * inv_sqrt2;
                r += frame[7] * inv_sqrt2;
            }
            out.push(l * 0.65);
            out.push(r * 0.65);
        } else {
            for ch in 0..dst_ch {
                out.push(frame[ch.min(src_ch - 1)]);
            }
        }
    }
}

pub struct SincResampler {
    inner: Async<f32>,
    channels: usize,
    src_rate: u32,
    dst_rate: u32,
    speed: f32,
    quality: ResamplerQuality,
    pending_in: Vec<f32>,
    out_buf: Vec<f32>,
    out_pos: usize,
    flushed: bool,
}

impl SincResampler {
    pub fn new(
        channels: usize,
        src_rate: u32,
        dst_rate: u32,
        speed: f32,
        quality: ResamplerQuality,
    ) -> Result<Self> {
        let channels = channels.max(1);
        let speed = if speed.is_finite() {
            speed.clamp(0.5, 2.0)
        } else {
            1.0
        };
        let ratio = (dst_rate as f64) / (src_rate as f64 * speed as f64);
        let chunk_size = 1024;
        let inner = Async::<f32>::new_sinc(
            ratio,
            4.0,
            &quality.sinc_params(),
            chunk_size,
            channels,
            FixedAsync::Input,
        )
        .context("Could not initialize Rubato sinc resampler")?;
        Ok(Self {
            inner,
            channels,
            src_rate,
            dst_rate,
            speed,
            quality,
            pending_in: Vec::with_capacity(chunk_size * channels * 2),
            out_buf: Vec::new(),
            out_pos: 0,
            flushed: false,
        })
    }

    pub fn quality(&self) -> ResamplerQuality {
        self.quality
    }

    pub fn set_speed(&mut self, speed: f32) {
        let speed = if speed.is_finite() {
            speed.clamp(0.5, 2.0)
        } else {
            1.0
        };
        if (speed - self.speed).abs() < 1e-4 {
            return;
        }
        self.speed = speed;
        let ratio = (self.dst_rate as f64) / (self.src_rate as f64 * speed as f64);
        let _ = self.inner.set_resample_ratio(ratio, true);
    }

    pub fn reset(&mut self) {
        self.inner.reset();
        self.pending_in.clear();
        self.out_buf.clear();
        self.out_pos = 0;
        self.flushed = false;
    }

    /// Push interleaved input samples (already matching `self.channels`).
    pub fn push_input(&mut self, samples: &[f32]) {
        self.pending_in.extend_from_slice(samples);
    }

    /// Process available full chunks into the internal output queue.
    pub fn process_available(&mut self) -> Result<()> {
        let needed_frames = self.inner.input_frames_next();
        let needed_samples = needed_frames * self.channels;
        while self.pending_in.len() >= needed_samples {
            let chunk: Vec<f32> = self.pending_in.drain(..needed_samples).collect();
            let adapter = InterleavedSlice::new(&chunk, self.channels, needed_frames)
                .context("Invalid resampler input slice")?;
            let max_out = self.inner.output_frames_next();
            let mut out_buf = rubato::audioadapter_buffers::owned::InterleavedOwned::new(
                0.0f32,
                self.channels,
                max_out,
            );
            let (_, out_frames) = self
                .inner
                .process_into_buffer(&adapter, &mut out_buf, None)?;
            let mut data = out_buf.take_data();
            data.truncate(out_frames * self.channels);
            self.append_output(data);
        }
        Ok(())
    }

    /// Flush remaining tail frames at end-of-stream so no samples are lost at track boundaries.
    pub fn finish(&mut self) -> Result<()> {
        if self.flushed {
            return Ok(());
        }
        self.flushed = true;
        let partial_frames = self.pending_in.len() / self.channels;
        if partial_frames == 0 {
            return Ok(());
        }
        let needed_frames = self.inner.input_frames_next();
        let mut padded = std::mem::take(&mut self.pending_in);
        padded.resize(needed_frames * self.channels, 0.0);
        let adapter = InterleavedSlice::new(&padded, self.channels, needed_frames)
            .context("Invalid resampler tail slice")?;
        let indexing = Indexing {
            input_offset: 0,
            output_offset: 0,
            partial_len: Some(partial_frames),
            active_channels_mask: None,
        };
        let max_out = self.inner.output_frames_next();
        let mut out_buf = rubato::audioadapter_buffers::owned::InterleavedOwned::new(
            0.0f32,
            self.channels,
            max_out,
        );
        let (_, out_frames) =
            self.inner
                .process_into_buffer(&adapter, &mut out_buf, Some(&indexing))?;
        let expected_tail = ((partial_frames as f64) * (self.dst_rate as f64)
            / (self.src_rate as f64 * self.speed as f64))
            .round() as usize;
        let valid_frames = out_frames.min(expected_tail);
        let mut data = out_buf.take_data();
        data.truncate(valid_frames * self.channels);
        self.append_output(data);
        Ok(())
    }

    fn append_output(&mut self, mut data: Vec<f32>) {
        if self.out_pos >= self.out_buf.len() {
            self.out_buf = data;
            self.out_pos = 0;
        } else {
            self.out_buf.append(&mut data);
        }
    }

    pub fn pop_sample(&mut self) -> Option<f32> {
        if self.out_pos >= self.out_buf.len() {
            return None;
        }
        let s = self.out_buf[self.out_pos];
        self.out_pos += 1;
        if self.out_pos >= self.out_buf.len() {
            self.out_buf.clear();
            self.out_pos = 0;
        }
        Some(s)
    }

    pub fn has_output(&self) -> bool {
        self.out_pos < self.out_buf.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sinc_resampler_converts_44100_to_48000_cleanly() {
        let mut r = SincResampler::new(2, 44_100, 48_000, 1.0, ResamplerQuality::High).unwrap();
        let mut input = Vec::with_capacity(4410 * 2);
        for i in 0..4410 {
            let s = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 44_100.0).sin() * 0.5;
            input.push(s);
            input.push(s);
        }
        r.push_input(&input);
        r.process_available().unwrap();
        r.finish().unwrap();

        let mut out = Vec::new();
        while let Some(s) = r.pop_sample() {
            out.push(s);
        }
        let out_frames = out.len() / 2;
        assert!(
            (out_frames as i64 - 4800).abs() < 300,
            "expected ~4800 frames, got {out_frames}"
        );
        let peak = out.iter().copied().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!((peak - 0.5).abs() < 0.08, "unexpected peak {peak}");
    }
}
