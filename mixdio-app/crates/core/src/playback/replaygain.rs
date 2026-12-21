// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Offline EBU R128 / ReplayGain 2.0 loudness & true-peak scanner and atomic tag writer.

use super::decoder::UniversalDecoder;
use anyhow::{Context, Result, anyhow};
use ebur128::{EbuR128, Mode};
use lofty::{
    config::WriteOptions,
    file::{AudioFile, TaggedFileExt},
    probe::Probe,
    tag::{ItemKey, Tag},
};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

/// Standard ReplayGain 2.0 reference loudness (-18.0 LUFS).
const REPLAYGAIN_REF_LUFS: f64 = -18.0;

#[derive(Clone, Debug, PartialEq)]
pub struct ReplayGainResult {
    pub path: PathBuf,
    pub track_gain_db: f64,
    pub track_peak: f64,
    pub album_gain_db: Option<f64>,
    pub album_peak: Option<f64>,
}

fn analyze_file_state(path: &Path) -> Result<(EbuR128, f64, f64)> {
    let mut decoder = UniversalDecoder::open(path)?;
    let channels = u32::from(decoder.channels());
    let rate = decoder.sample_rate();
    let mut ebu = EbuR128::new(channels, rate, Mode::I | Mode::TRUE_PEAK)
        .map_err(|e| anyhow!("Cannot initialize EBU R128 analyzer: {e:?}"))?;
    let mut buf = Vec::with_capacity(4096 * channels as usize);
    let mut total_samples = 0usize;
    loop {
        let n = decoder.read_samples(&mut buf, 4096 * channels as usize);
        if n == 0 {
            break;
        }
        total_samples += n;
        ebu.add_frames_f32(&buf[..n])
            .map_err(|e| anyhow!("EBU R128 frame error: {e:?}"))?;
    }
    if total_samples == 0 {
        anyhow::bail!("No audio frames decoded from {}", path.display());
    }
    let lufs = ebu
        .loudness_global()
        .map_err(|e| anyhow!("EBU R128 loudness error: {e:?}"))?;
    let gain_db = if lufs.is_finite() {
        (REPLAYGAIN_REF_LUFS - lufs).clamp(-48.0, 24.0)
    } else {
        0.0
    };
    let mut peak = 0.0f64;
    for ch in 0..channels {
        if let Ok(p) = ebu.true_peak(ch)
            && p.is_finite()
        {
            peak = peak.max(p);
        }
    }
    Ok((ebu, gain_db, peak.max(0.000_001)))
}

/// Scan a group of tracks (an album or single track) offline using EBU R128 + True Peak.
pub fn scan_group(paths: &[PathBuf], cancel: &AtomicBool) -> Result<Vec<ReplayGainResult>> {
    let mut states = Vec::with_capacity(paths.len());
    let mut track_stats = Vec::with_capacity(paths.len());
    for path in paths {
        if cancel.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        let (state, gain, peak) = analyze_file_state(path)?;
        states.push(state);
        track_stats.push((path.clone(), gain, peak));
    }
    let (album_gain, album_peak) = if states.len() > 1 {
        let album_lufs = EbuR128::loudness_global_multiple(states.iter()).ok();
        let gain = album_lufs
            .filter(|v| v.is_finite())
            .map(|lufs| (REPLAYGAIN_REF_LUFS - lufs).clamp(-48.0, 24.0))
            .or_else(|| {
                let sum: f64 = track_stats.iter().map(|(_, g, _)| *g).sum();
                Some(sum / track_stats.len() as f64)
            });
        let peak = track_stats
            .iter()
            .map(|(_, _, p)| *p)
            .fold(0.0f64, f64::max);
        (gain, Some(peak.max(0.000_001)))
    } else {
        (None, None)
    };
    Ok(track_stats
        .into_iter()
        .map(|(path, track_gain_db, track_peak)| ReplayGainResult {
            path,
            track_gain_db,
            track_peak,
            album_gain_db: album_gain,
            album_peak,
        })
        .collect())
}

/// Write ReplayGain 2.0 tags into a local audio file atomically via a temp copy + swap.
pub fn write_replaygain_tags(result: &ReplayGainResult) -> Result<()> {
    let path = &result.path;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    // Skip read-only formats without Lofty tag write support (DSF/DFF/CUE virtual paths).
    if matches!(ext.as_str(), "dsf" | "dff" | "caf" | "mka" | "webm") {
        return Ok(());
    }
    let mut tagged = Probe::open(path)
        .with_context(|| format!("Cannot open {}", path.display()))?
        .read()
        .with_context(|| format!("Cannot read tags from {}", path.display()))?;
    let tag_type = tagged.primary_tag_type();
    if tagged.primary_tag().is_none() {
        tagged.insert_tag(Tag::new(tag_type));
    }
    let Some(tag) = tagged.primary_tag_mut() else {
        return Ok(());
    };
    tag.insert_text(
        ItemKey::ReplayGainTrackGain,
        format!("{:+.2} dB", result.track_gain_db),
    );
    tag.insert_text(
        ItemKey::ReplayGainTrackPeak,
        format!("{:.6}", result.track_peak),
    );
    if let Some(ag) = result.album_gain_db {
        tag.insert_text(ItemKey::ReplayGainAlbumGain, format!("{ag:+.2} dB"));
    }
    if let Some(ap) = result.album_peak {
        tag.insert_text(ItemKey::ReplayGainAlbumPeak, format!("{ap:.6}"));
    }

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut src = std::fs::File::open(path)?;
        std::io::copy(&mut src, temp.as_file_mut())?;
        if let Ok(meta) = src.metadata() {
            let _ = temp.as_file().set_permissions(meta.permissions());
        }
    }
    use std::io::{Seek, SeekFrom};
    temp.as_file_mut().seek(SeekFrom::Start(0))?;
    tagged
        .save_to(temp.as_file_mut(), WriteOptions::default())
        .with_context(|| format!("Cannot write ReplayGain tags to {}", path.display()))?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_and_writes_replaygain_tags_offline() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for i in 0..44_100 {
            let s = ((2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 44_100.0).sin()
                * 0.25
                * i16::MAX as f32) as i16;
            writer.write_sample(s).unwrap();
            writer.write_sample(s).unwrap();
        }
        writer.finalize().unwrap();

        let cancel = AtomicBool::new(false);
        let results = scan_group(std::slice::from_ref(&path), &cancel).unwrap();
        assert_eq!(results.len(), 1);
        assert!(results[0].track_gain_db.is_finite());
        assert!(results[0].track_peak > 0.2 && results[0].track_peak < 0.35);

        write_replaygain_tags(&results[0]).unwrap();
        let tagged = Probe::open(&path).unwrap().read().unwrap();
        let tag = tagged.primary_tag().unwrap();
        assert!(tag.get_string(ItemKey::ReplayGainTrackGain).is_some());
        assert!(tag.get_string(ItemKey::ReplayGainTrackPeak).is_some());
    }
}
