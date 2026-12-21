// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Pure-Rust DSD (`.dsf` and `.dff` / DSDIFF) parser, metadata reader, and
//! 64-bit windowed-sinc FIR decimation decoder to high-resolution PCM.

use anyhow::{Context, Result, bail};
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
    time::Duration,
};

const DSD64_RATE: u32 = 2_822_400;
const FIR_TAPS_PER_PHASE: usize = 4; // 4 bytes = 32 DSD bits per polyphase tap group
const FIR_BYTES: usize = 8; // 64-tap windowed-sinc FIR (8 DSD bytes)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DsdFormat {
    Dsf,
    Dff,
}

#[derive(Clone, Debug)]
pub struct DsdInfo {
    pub format: DsdFormat,
    pub dsd_rate: u32,
    pub pcm_rate: u32,
    pub decimation: usize,
    pub channels: u16,
    pub total_dsd_samples_per_channel: u64,
    pub duration_secs: f64,
    pub data_offset: u64,
    pub data_bytes: u64,
    pub block_size_per_channel: usize,
    pub lsb_first: bool,
    pub id3_offset: Option<u64>,
    pub dff_artist: Option<String>,
    pub dff_title: Option<String>,
}

impl DsdInfo {
    pub fn dsd_label(&self) -> String {
        let mult = (self.dsd_rate + DSD64_RATE / 2) / DSD64_RATE;
        match mult {
            1 => "DSD64".into(),
            2 => "DSD128".into(),
            4 => "DSD256".into(),
            8 => "DSD512".into(),
            _ => format!("DSD ({:.2} MHz)", self.dsd_rate as f64 / 1_000_000.),
        }
    }
}

fn read_u32_le(r: &mut impl Read) -> Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64_le(r: &mut impl Read) -> Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

fn read_u16_be(r: &mut impl Read) -> Result<u16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_be_bytes(b))
}

fn read_u32_be(r: &mut impl Read) -> Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b))
}

fn read_u64_be(r: &mut impl Read) -> Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_be_bytes(b))
}

fn choose_decimation(dsd_rate: u32) -> (usize, u32) {
    // Target 88.2 kHz for DSD64, 176.4 kHz for DSD128/256/512 so high-res detail is preserved.
    let target = if dsd_rate <= DSD64_RATE + 100_000 {
        88_200
    } else {
        176_400
    };
    let mut dec = (dsd_rate / target).max(8) as usize;
    // Decimation must be a multiple of 8 (1 DSD byte = 8 bits) for fast byte-table FIR.
    dec = (dec / 8).max(1) * 8;
    let pcm_rate = (dsd_rate as usize / dec).max(44_100) as u32;
    (dec, pcm_rate)
}

pub fn probe_dsd(path: &Path) -> Result<DsdInfo> {
    let mut file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic)?;
    file.seek(SeekFrom::Start(0))?;
    match &magic {
        b"DSD " => parse_dsf(&mut file),
        b"FRM8" => parse_dff(&mut file),
        _ => bail!("Not a valid DSF or DSDIFF file: {}", path.display()),
    }
}

fn parse_dsf(file: &mut File) -> Result<DsdInfo> {
    let file_len = file.metadata()?.len();
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic)?;
    if &magic != b"DSD " {
        bail!("Invalid DSF header");
    }
    let dsd_chunk_size = read_u64_le(file)?;
    let _total_size = read_u64_le(file)?;
    let id3_ptr = read_u64_le(file)?;
    if dsd_chunk_size > 28 {
        file.seek(SeekFrom::Start(dsd_chunk_size))?;
    }

    // fmt chunk
    file.read_exact(&mut magic)?;
    if &magic != b"fmt " {
        bail!("Missing DSF fmt chunk");
    }
    let fmt_size = read_u64_le(file)?;
    let fmt_start = file.stream_position()? - 12;
    let _format_version = read_u32_le(file)?;
    let format_id = read_u32_le(file)?;
    if format_id != 0 {
        bail!("Unsupported DSF format id {format_id} (expected raw DSD)");
    }
    let _channel_type = read_u32_le(file)?;
    let channels = read_u32_le(file)?;
    if channels == 0 || channels > 8 {
        bail!("Unsupported DSF channel count {channels}");
    }
    let dsd_rate = read_u32_le(file)?;
    let bits_per_sample = read_u32_le(file)?;
    let sample_count = read_u64_le(file)?;
    let block_size = read_u32_le(file)? as usize;
    let _reserved = read_u32_le(file)?;
    if dsd_rate < 1_000_000 || block_size == 0 {
        bail!("Invalid DSF stream parameters");
    }

    // Seek to data chunk
    file.seek(SeekFrom::Start(fmt_start + fmt_size))?;
    file.read_exact(&mut magic)?;
    if &magic != b"data" {
        bail!("Missing DSF data chunk");
    }
    let data_chunk_size = read_u64_le(file)?;
    let data_offset = file.stream_position()?;
    let data_bytes = data_chunk_size
        .saturating_sub(12)
        .min(file_len.saturating_sub(data_offset));
    let (decimation, pcm_rate) = choose_decimation(dsd_rate);
    let duration_secs = sample_count as f64 / dsd_rate as f64;
    let id3_offset = (id3_ptr > data_offset && id3_ptr < file_len).then_some(id3_ptr);

    Ok(DsdInfo {
        format: DsdFormat::Dsf,
        dsd_rate,
        pcm_rate,
        decimation,
        channels: channels as u16,
        total_dsd_samples_per_channel: sample_count,
        duration_secs,
        data_offset,
        data_bytes,
        block_size_per_channel: block_size,
        lsb_first: bits_per_sample == 1,
        id3_offset,
        dff_artist: None,
        dff_title: None,
    })
}

fn parse_dff(file: &mut File) -> Result<DsdInfo> {
    let file_len = file.metadata()?.len();
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic)?;
    if &magic != b"FRM8" {
        bail!("Invalid DSDIFF header");
    }
    let form_size = read_u64_be(file)?;
    let form_end = (12 + form_size).min(file_len);
    file.read_exact(&mut magic)?;
    if &magic != b"DSD " {
        bail!("Unsupported DSDIFF form type");
    }

    let mut dsd_rate = 0u32;
    let mut channels = 0u16;
    let mut data_offset = 0u64;
    let mut data_bytes = 0u64;
    let mut dff_artist = None;
    let mut dff_title = None;
    let mut id3_offset = None;

    while file.stream_position()? + 12 <= form_end {
        let mut id = [0u8; 4];
        if file.read_exact(&mut id).is_err() {
            break;
        }
        let size = read_u64_be(file)?;
        let chunk_data = file.stream_position()?;
        let next = chunk_data.saturating_add(size + (size & 1));
        match &id {
            b"PROP" => {
                let mut prop_type = [0u8; 4];
                file.read_exact(&mut prop_type)?;
                if &prop_type == b"SND " {
                    let prop_end = chunk_data.saturating_add(size).min(form_end);
                    while file.stream_position()? + 12 <= prop_end {
                        let mut sub_id = [0u8; 4];
                        if file.read_exact(&mut sub_id).is_err() {
                            break;
                        }
                        let sub_size = read_u64_be(file)?;
                        let sub_data = file.stream_position()?;
                        let sub_next = sub_data.saturating_add(sub_size + (sub_size & 1));
                        match &sub_id {
                            b"FS  " if sub_size >= 4 => dsd_rate = read_u32_be(file)?,
                            b"CHNL" if sub_size >= 2 => channels = read_u16_be(file)?,
                            b"CMPR" if sub_size >= 4 => {
                                let mut cmpr = [0u8; 4];
                                file.read_exact(&mut cmpr)?;
                                if &cmpr != b"DSD " {
                                    bail!(
                                        "DST-compressed DSDIFF is not supported (only uncompressed DSD)"
                                    );
                                }
                            }
                            _ => {}
                        }
                        file.seek(SeekFrom::Start(sub_next.min(prop_end)))?;
                    }
                }
            }
            b"DSD " => {
                data_offset = chunk_data;
                data_bytes = size.min(file_len.saturating_sub(chunk_data));
            }
            b"DIIN" => {
                let diin_end = chunk_data.saturating_add(size).min(form_end);
                while file.stream_position()? + 12 <= diin_end {
                    let mut sub_id = [0u8; 4];
                    if file.read_exact(&mut sub_id).is_err() {
                        break;
                    }
                    let sub_size = read_u64_be(file)?;
                    let sub_data = file.stream_position()?;
                    let sub_next = sub_data.saturating_add(sub_size + (sub_size & 1));
                    if matches!(&sub_id, b"DIAR" | b"DITI") && sub_size >= 4 {
                        let text_len = read_u32_be(file)? as usize;
                        let mut buf = vec![0u8; text_len.min(sub_size as usize - 4)];
                        if file.read_exact(&mut buf).is_ok() {
                            let text = String::from_utf8_lossy(&buf).trim().to_owned();
                            if !text.is_empty() {
                                if &sub_id == b"DIAR" {
                                    dff_artist = Some(text);
                                } else {
                                    dff_title = Some(text);
                                }
                            }
                        }
                    }
                    file.seek(SeekFrom::Start(sub_next.min(diin_end)))?;
                }
            }
            b"ID3 " => {
                id3_offset = Some(chunk_data);
            }
            _ => {}
        }
        if next >= form_end || next <= chunk_data {
            break;
        }
        file.seek(SeekFrom::Start(next))?;
    }

    if dsd_rate < 1_000_000 || channels == 0 || channels > 8 || data_offset == 0 {
        bail!("Incomplete DSDIFF audio properties");
    }
    let total_dsd_samples_per_channel = (data_bytes / u64::from(channels)) * 8;
    let (decimation, pcm_rate) = choose_decimation(dsd_rate);
    let duration_secs = total_dsd_samples_per_channel as f64 / dsd_rate as f64;

    Ok(DsdInfo {
        format: DsdFormat::Dff,
        dsd_rate,
        pcm_rate,
        decimation,
        channels,
        total_dsd_samples_per_channel,
        duration_secs,
        data_offset,
        data_bytes,
        block_size_per_channel: 1,
        lsb_first: false,
        id3_offset,
        dff_artist,
        dff_title,
    })
}

/// Read embedded ID3v2 tag bytes from a DSF/DFF file if present.
pub fn read_dsd_id3_bytes(path: &Path, info: &DsdInfo) -> Option<Vec<u8>> {
    let offset = info.id3_offset?;
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if offset >= len {
        return None;
    }
    let max_len = (len - offset).min(16 * 1024 * 1024) as usize;
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0u8; max_len];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

/// Build a Blackman-Harris windowed-sinc 64-tap FIR byte lookup table `[byte_index][byte_val]`.
fn build_fir_lut(decimation: usize, lsb_first: bool) -> [[f64; 256]; FIR_BYTES] {
    let n = FIR_BYTES * 8; // 64 taps
    let center = (n as f64 - 1.0) / 2.0;
    // Cutoff slightly below Nyquist of output PCM rate to reject ultrasonic DSD noise shaping.
    let cutoff = 0.44 / decimation as f64;
    let mut coeffs = [0.0f64; FIR_BYTES * 8];
    let mut sum = 0.0f64;
    for (i, c) in coeffs.iter_mut().enumerate() {
        let x = i as f64 - center;
        let sinc = if x.abs() < 1e-12 {
            2.0 * cutoff
        } else {
            (2.0 * std::f64::consts::PI * cutoff * x).sin() / (std::f64::consts::PI * x)
        };
        let t = i as f64 / (n - 1) as f64;
        // 4-term Blackman-Harris window (>92 dB stopband attenuation against DSD noise floor).
        let w = 0.35875 - 0.48829 * (2.0 * std::f64::consts::PI * t).cos()
            + 0.14128 * (4.0 * std::f64::consts::PI * t).cos()
            - 0.01168 * (6.0 * std::f64::consts::PI * t).cos();
        *c = sinc * w;
        sum += *c;
    }
    // Standard SACD/DSD +6 dB (or +3.5 dB headroom-safe) PCM normalization.
    let scale = if sum > 0.0 { 1.5 / sum } else { 1.0 };
    for c in &mut coeffs {
        *c *= scale;
    }

    let mut lut = [[0.0f64; 256]; FIR_BYTES];
    for (byte_idx, table) in lut.iter_mut().enumerate() {
        for (byte_val, entry) in table.iter_mut().enumerate() {
            let mut acc = 0.0f64;
            for bit in 0..8 {
                let bit_set = if lsb_first {
                    (byte_val >> bit) & 1 != 0
                } else {
                    (byte_val >> (7 - bit)) & 1 != 0
                };
                let s = if bit_set { 1.0 } else { -1.0 };
                acc += s * coeffs[byte_idx * 8 + bit];
            }
            *entry = acc;
        }
    }
    lut
}

pub struct DsdDecoder {
    reader: BufReader<File>,
    info: DsdInfo,
    lut: [[f64; 256]; FIR_BYTES],
    bytes_per_pcm_step: usize,
    total_pcm_frames: u64,
    pcm_frame_pos: u64,
    // Per-channel circular history of recent DSD bytes for FIR convolution.
    history: Vec<[u8; FIR_BYTES]>,
    // Raw channel buffers for the current DSF block or DFF chunk.
    block_buf: Vec<u8>,
    block_pos: usize,
    block_valid: usize,
    // Decoded PCM staging buffer (interleaved f32).
    pcm_buf: Vec<f32>,
    pcm_idx: usize,
}

impl DsdDecoder {
    pub fn open(path: &Path) -> Result<Self> {
        let info = probe_dsd(path)?;
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(info.data_offset))?;
        let lut = build_fir_lut(info.decimation, info.lsb_first);
        let bytes_per_pcm_step = (info.decimation / 8).max(1);
        let total_pcm_frames = info.total_dsd_samples_per_channel / info.decimation as u64;
        let channels = info.channels as usize;
        let chunk_bytes = match info.format {
            DsdFormat::Dsf => info.block_size_per_channel * channels,
            DsdFormat::Dff => 4096 * channels,
        };
        // Initialize history to alternating 0x69 (DSD silence pattern).
        let history = vec![[0x69u8; FIR_BYTES]; channels];
        Ok(Self {
            reader: BufReader::with_capacity(64 * 1024, file),
            info,
            lut,
            bytes_per_pcm_step,
            total_pcm_frames,
            pcm_frame_pos: 0,
            history,
            block_buf: vec![0u8; chunk_bytes],
            block_pos: 0,
            block_valid: 0,
            pcm_buf: Vec::with_capacity(4096 * channels),
            pcm_idx: 0,
        })
    }

    pub fn info(&self) -> &DsdInfo {
        &self.info
    }

    pub fn channels(&self) -> u16 {
        self.info.channels
    }

    pub fn sample_rate(&self) -> u32 {
        self.info.pcm_rate
    }

    pub fn total_duration(&self) -> Duration {
        Duration::from_secs_f64(self.info.duration_secs.max(0.0))
    }

    pub fn seek(&mut self, to: Duration) -> Result<()> {
        let target_pcm = ((to.as_secs_f64() * self.info.pcm_rate as f64).round() as u64)
            .min(self.total_pcm_frames);
        let target_dsd_byte = target_pcm * self.bytes_per_pcm_step as u64;
        let channels = self.info.channels as u64;

        match self.info.format {
            DsdFormat::Dsf => {
                let bsz = self.info.block_size_per_channel as u64;
                let block_idx = target_dsd_byte / bsz;
                let within_block = (target_dsd_byte % bsz) as usize;
                let file_off = self.info.data_offset + block_idx * bsz * channels;
                self.reader.seek(SeekFrom::Start(file_off))?;
                self.block_valid = 0;
                self.block_pos = 0;
                if within_block > 0 && self.refill_block()? {
                    self.block_pos = within_block.min(self.block_valid);
                }
            }
            DsdFormat::Dff => {
                let file_off = self.info.data_offset + target_dsd_byte * channels;
                self.reader.seek(SeekFrom::Start(file_off))?;
                self.block_valid = 0;
                self.block_pos = 0;
            }
        }
        self.history.fill([0x69u8; FIR_BYTES]);
        self.pcm_buf.clear();
        self.pcm_idx = 0;
        self.pcm_frame_pos = target_pcm;
        Ok(())
    }

    fn refill_block(&mut self) -> Result<bool> {
        let pos = self.reader.stream_position()?;
        let data_end = self.info.data_offset + self.info.data_bytes;
        if pos >= data_end {
            return Ok(false);
        }
        let remaining = (data_end - pos) as usize;
        let channels = self.info.channels as usize;
        let want = self.block_buf.len().min(remaining);
        let aligned = match self.info.format {
            DsdFormat::Dsf => {
                let full_block = self.info.block_size_per_channel * channels;
                if want < full_block {
                    return Ok(false);
                }
                full_block
            }
            DsdFormat::Dff => (want / channels) * channels,
        };
        if aligned == 0 {
            return Ok(false);
        }
        self.reader.read_exact(&mut self.block_buf[..aligned])?;
        self.block_pos = 0;
        self.block_valid = match self.info.format {
            DsdFormat::Dsf => self.info.block_size_per_channel,
            DsdFormat::Dff => aligned / channels,
        };
        Ok(true)
    }

    fn next_dsd_bytes(&mut self, out: &mut [u8]) -> Result<bool> {
        if self.block_pos >= self.block_valid && !self.refill_block()? {
            return Ok(false);
        }
        let channels = self.info.channels as usize;
        match self.info.format {
            DsdFormat::Dsf => {
                let bsz = self.info.block_size_per_channel;
                for (ch, dst) in out.iter_mut().enumerate().take(channels) {
                    *dst = self.block_buf[ch * bsz + self.block_pos];
                }
            }
            DsdFormat::Dff => {
                let base = self.block_pos * channels;
                out[..channels].copy_from_slice(&self.block_buf[base..base + channels]);
            }
        }
        self.block_pos += 1;
        Ok(true)
    }

    fn decode_chunk(&mut self) -> Result<bool> {
        self.pcm_buf.clear();
        self.pcm_idx = 0;
        let channels = self.info.channels as usize;
        let mut frame_bytes = [0u8; 8];
        let frames_to_produce = 512.min(self.total_pcm_frames.saturating_sub(self.pcm_frame_pos));
        if frames_to_produce == 0 {
            return Ok(false);
        }
        let step = self.bytes_per_pcm_step;
        let _ = FIR_TAPS_PER_PHASE;
        for _ in 0..frames_to_produce {
            for _ in 0..step {
                if !self.next_dsd_bytes(&mut frame_bytes[..channels])? {
                    return Ok(!self.pcm_buf.is_empty());
                }
                for (ch, &b) in frame_bytes.iter().enumerate().take(channels) {
                    let h = &mut self.history[ch];
                    h.copy_within(1..FIR_BYTES, 0);
                    h[FIR_BYTES - 1] = b;
                }
            }
            for ch in 0..channels {
                let h = &self.history[ch];
                let mut acc = 0.0f64;
                for (lut_row, &byte) in self.lut.iter().zip(h.iter()) {
                    acc += lut_row[byte as usize];
                }
                self.pcm_buf.push(acc.clamp(-1.0, 1.0) as f32);
            }
            self.pcm_frame_pos += 1;
        }
        Ok(!self.pcm_buf.is_empty())
    }

    pub fn next_sample(&mut self) -> Option<f32> {
        if self.pcm_idx >= self.pcm_buf.len() {
            match self.decode_chunk() {
                Ok(true) => {}
                _ => return None,
            }
        }
        let sample = self.pcm_buf[self.pcm_idx];
        self.pcm_idx += 1;
        Some(sample)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_test_dsf(path: &Path, channels: u32, dsd_rate: u32, seconds: f64) {
        let block_size = 4096u32;
        let samples_per_ch = (dsd_rate as f64 * seconds) as u64;
        let bytes_per_ch = samples_per_ch.div_ceil(8);
        let blocks = bytes_per_ch.div_ceil(u64::from(block_size));
        let data_bytes = blocks * u64::from(block_size) * u64::from(channels);
        let total_size = 28 + 52 + 12 + data_bytes;

        let mut f = File::create(path).unwrap();
        f.write_all(b"DSD ").unwrap();
        f.write_all(&28u64.to_le_bytes()).unwrap();
        f.write_all(&total_size.to_le_bytes()).unwrap();
        f.write_all(&0u64.to_le_bytes()).unwrap();

        f.write_all(b"fmt ").unwrap();
        f.write_all(&52u64.to_le_bytes()).unwrap();
        f.write_all(&1u32.to_le_bytes()).unwrap();
        f.write_all(&0u32.to_le_bytes()).unwrap();
        f.write_all(&2u32.to_le_bytes()).unwrap();
        f.write_all(&channels.to_le_bytes()).unwrap();
        f.write_all(&dsd_rate.to_le_bytes()).unwrap();
        f.write_all(&1u32.to_le_bytes()).unwrap();
        f.write_all(&samples_per_ch.to_le_bytes()).unwrap();
        f.write_all(&block_size.to_le_bytes()).unwrap();
        f.write_all(&0u32.to_le_bytes()).unwrap();

        f.write_all(b"data").unwrap();
        f.write_all(&(12 + data_bytes).to_le_bytes()).unwrap();

        // Simple 1st-order sigma-delta modulated 440 Hz sine wave.
        let mut phase = 0.0f64;
        let inc = 2.0 * std::f64::consts::PI * 440.0 / dsd_rate as f64;
        let mut integrator = [0.0f64; 2];
        for _ in 0..blocks {
            let mut ch_blocks = vec![vec![0u8; block_size as usize]; channels as usize];
            for b in 0..block_size as usize {
                for bit in 0..8 {
                    let target = phase.sin() * 0.5;
                    phase += inc;
                    for (ch, slot) in ch_blocks.iter_mut().enumerate() {
                        let out = if integrator[ch] >= 0.0 { 1.0 } else { -1.0 };
                        integrator[ch] += target - out;
                        if out > 0.0 {
                            slot[b] |= 1 << bit;
                        }
                    }
                }
            }
            for ch in ch_blocks {
                f.write_all(&ch).unwrap();
            }
        }
    }

    #[test]
    fn dsf_decodes_and_seeks_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.dsf");
        write_test_dsf(&path, 2, DSD64_RATE, 0.25);

        let info = probe_dsd(&path).unwrap();
        assert_eq!(info.format, DsdFormat::Dsf);
        assert_eq!(info.channels, 2);
        assert_eq!(info.dsd_label(), "DSD64");
        assert_eq!(info.pcm_rate, 88_200);
        assert!((info.duration_secs - 0.25).abs() < 0.01);

        let mut dec = DsdDecoder::open(&path).unwrap();
        let mut samples = Vec::new();
        while let Some(s) = dec.next_sample() {
            samples.push(s);
        }
        assert!(samples.len() > 20_000);
        let peak = samples.iter().copied().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!(peak > 0.2 && peak <= 1.0, "unexpected DSD peak {peak}");

        dec.seek(Duration::from_millis(100)).unwrap();
        let mut after_seek = 0usize;
        while dec.next_sample().is_some() {
            after_seek += 1;
        }
        assert!(after_seek > 10_000 && after_seek < samples.len());
    }
}
