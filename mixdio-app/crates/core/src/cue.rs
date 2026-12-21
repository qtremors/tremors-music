// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Pure-Rust CUE sheet parser for single-file and multi-file lossless album rips.

use anyhow::{Context, Result, bail};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq)]
pub struct CueSheet {
    pub cue_path: PathBuf,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub year: Option<u32>,
    pub disc: Option<u32>,
    pub catalog: Option<String>,
    pub replaygain_album_gain: Option<String>,
    pub replaygain_album_peak: Option<String>,
    pub tracks: Vec<CueTrack>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CueTrack {
    pub number: u32,
    pub audio_file: PathBuf,
    pub title: String,
    pub artist: String,
    pub composer: String,
    pub isrc: Option<String>,
    pub start_secs: f64,
    pub end_secs: Option<f64>,
}

/// Build a unique virtual path representing track `number` inside `cue_path`.
pub fn virtual_track_path(cue_path: &Path, number: u32) -> PathBuf {
    let mut os = cue_path.as_os_str().to_os_string();
    os.push(format!("#{number:02}"));
    PathBuf::from(os)
}

/// If `path` is a CUE virtual track path (`.../Album.cue#01`), return `(cue_path, track_number)`.
pub fn split_virtual_track_path(path: &Path) -> Option<(PathBuf, u32)> {
    let text = path.to_str()?;
    let (base, suffix) = text.rsplit_once('#')?;
    if !base.to_ascii_lowercase().ends_with(".cue") {
        return None;
    }
    let number: u32 = suffix.parse().ok()?;
    Some((PathBuf::from(base), number))
}

fn parse_cue_timestamp(raw: &str) -> Option<f64> {
    let mut parts = raw.trim().split(':');
    let mins: f64 = parts.next()?.parse().ok()?;
    let secs: f64 = parts.next()?.parse().ok()?;
    let frames: f64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || secs >= 60.0 || frames >= 75.0 {
        return None;
    }
    Some(mins * 60.0 + secs + frames / 75.0)
}

fn unquote(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].replace("\"\"", "\"")
    } else {
        trimmed.to_owned()
    }
}

fn parse_file_directive(rest: &str) -> Option<String> {
    let trimmed = rest.trim();
    if let Some(after_quote) = trimmed.strip_prefix('"') {
        let end = after_quote.find('"')?;
        return Some(after_quote[..end].to_owned());
    }
    // Unquoted: everything before the last whitespace-delimited type keyword (WAVE/MP3/BINARY/AIFF).
    let (name, _) = trimmed.rsplit_once(char::is_whitespace)?;
    Some(name.trim().to_owned())
}

fn resolve_audio_file(cue_dir: &Path, referenced: &str) -> Option<PathBuf> {
    // Normalize Windows separators inside CUE sheets when read on Linux.
    let normalized = referenced.replace('\\', "/");
    let direct = cue_dir.join(&normalized);
    if direct.is_file() {
        return Some(direct);
    }
    let filename = Path::new(&normalized).file_name()?;
    let same_dir = cue_dir.join(filename);
    if same_dir.is_file() {
        return Some(same_dir);
    }
    // Case-insensitive & extension-swapped fallback (common when .wav CUEs point to .flac/.wv/.ape).
    let target_lower = filename.to_string_lossy().to_ascii_lowercase();
    let target_stem = Path::new(filename)
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let entries: Vec<_> = fs::read_dir(cue_dir).ok()?.flatten().collect();
    for entry in &entries {
        if entry.file_name().to_string_lossy().to_ascii_lowercase() == target_lower
            && entry.path().is_file()
        {
            return Some(entry.path());
        }
    }
    let lossless_exts = [
        "flac", "wv", "ape", "wav", "aiff", "aif", "m4a", "alac", "opus",
    ];
    for ext in lossless_exts {
        let wanted = format!("{target_stem}.{ext}");
        for entry in &entries {
            if entry.file_name().to_string_lossy().to_ascii_lowercase() == wanted
                && entry.path().is_file()
            {
                return Some(entry.path());
            }
        }
    }
    None
}

pub fn parse_cue_file(path: &Path) -> Result<CueSheet> {
    let bytes = fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?;
    let content = match std::str::from_utf8(&bytes) {
        Ok(s) => s.strip_prefix('\u{feff}').unwrap_or(s).to_owned(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    };
    parse_cue_str(path, &content)
}

pub fn parse_cue_str(cue_path: &Path, content: &str) -> Result<CueSheet> {
    let cue_dir = cue_path.parent().unwrap_or_else(|| Path::new("."));
    let mut sheet = CueSheet {
        cue_path: cue_path.to_path_buf(),
        album: cue_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown Album")
            .to_owned(),
        album_artist: String::new(),
        genre: String::new(),
        year: None,
        disc: None,
        catalog: None,
        replaygain_album_gain: None,
        replaygain_album_peak: None,
        tracks: Vec::new(),
    };

    let mut current_file: Option<PathBuf> = None;
    let mut current_track: Option<CueTrack> = None;
    let mut current_index00: Option<f64> = None;
    let mut seen_index01 = false;

    let flush_track =
        |sheet: &mut CueSheet, track: Option<CueTrack>, seen_01: bool, idx00: Option<f64>| {
            if let Some(mut t) = track {
                if !seen_01 && let Some(start) = idx00 {
                    t.start_secs = start;
                }
                if t.artist.is_empty() {
                    t.artist = sheet.album_artist.clone();
                }
                if t.title.is_empty() {
                    t.title = format!("Track {:02}", t.number);
                }
                sheet.tracks.push(t);
            }
        };

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let (cmd, rest) = match line.split_once(char::is_whitespace) {
            Some((c, r)) => (c.to_ascii_uppercase(), r.trim()),
            None => continue,
        };
        match cmd.as_str() {
            "REM" => {
                if let Some((key, val)) = rest.split_once(char::is_whitespace) {
                    let val = unquote(val);
                    match key.to_ascii_uppercase().as_str() {
                        "GENRE" if sheet.genre.is_empty() => sheet.genre = val,
                        "DATE" if sheet.year.is_none() => {
                            sheet.year = val.get(..4).and_then(|y| y.parse().ok());
                        }
                        "DISCNUMBER" if sheet.disc.is_none() => {
                            sheet.disc = val.split('/').next().and_then(|d| d.trim().parse().ok());
                        }
                        "REPLAYGAIN_ALBUM_GAIN" => sheet.replaygain_album_gain = Some(val),
                        "REPLAYGAIN_ALBUM_PEAK" => sheet.replaygain_album_peak = Some(val),
                        _ => {}
                    }
                }
            }
            "CATALOG" => sheet.catalog = Some(unquote(rest)),
            "FILE" => {
                flush_track(
                    &mut sheet,
                    current_track.take(),
                    seen_index01,
                    current_index00,
                );
                seen_index01 = false;
                current_index00 = None;
                if let Some(filename) = parse_file_directive(rest) {
                    current_file = resolve_audio_file(cue_dir, &filename);
                }
            }
            "TRACK" => {
                flush_track(
                    &mut sheet,
                    current_track.take(),
                    seen_index01,
                    current_index00,
                );
                seen_index01 = false;
                current_index00 = None;
                let mut parts = rest.split_whitespace();
                let num = parts.next().and_then(|n| n.parse::<u32>().ok());
                let kind = parts.next().unwrap_or("");
                if let (Some(number), Some(audio_file)) = (num, current_file.clone())
                    && kind.eq_ignore_ascii_case("AUDIO")
                {
                    current_track = Some(CueTrack {
                        number,
                        audio_file,
                        title: String::new(),
                        artist: String::new(),
                        composer: String::new(),
                        isrc: None,
                        start_secs: 0.0,
                        end_secs: None,
                    });
                }
            }
            "TITLE" => {
                let value = unquote(rest);
                if let Some(track) = &mut current_track {
                    track.title = value;
                } else {
                    sheet.album = value;
                }
            }
            "PERFORMER" => {
                let value = unquote(rest);
                if let Some(track) = &mut current_track {
                    track.artist = value;
                } else {
                    sheet.album_artist = value;
                }
            }
            "SONGWRITER" => {
                let value = unquote(rest);
                if let Some(track) = &mut current_track {
                    track.composer = value;
                }
            }
            "ISRC" => {
                if let Some(track) = &mut current_track {
                    track.isrc = Some(unquote(rest));
                }
            }
            "INDEX" => {
                if let Some(track) = &mut current_track {
                    let mut parts = rest.split_whitespace();
                    let idx_num = parts.next().and_then(|s| s.parse::<u32>().ok());
                    let ts = parts.next().and_then(parse_cue_timestamp);
                    if let (Some(idx), Some(secs)) = (idx_num, ts) {
                        if idx == 1 {
                            track.start_secs = secs;
                            seen_index01 = true;
                        } else if idx == 0 {
                            current_index00 = Some(secs);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    flush_track(
        &mut sheet,
        current_track.take(),
        seen_index01,
        current_index00,
    );

    if sheet.tracks.is_empty() {
        bail!(
            "CUE sheet has no playable audio tracks: {}",
            cue_path.display()
        );
    }

    // Assign end_secs for consecutive tracks sharing the same backing audio file.
    for i in 0..sheet.tracks.len().saturating_sub(1) {
        if sheet.tracks[i].audio_file == sheet.tracks[i + 1].audio_file {
            let next_start = sheet.tracks[i + 1].start_secs;
            if next_start > sheet.tracks[i].start_secs {
                sheet.tracks[i].end_secs = Some(next_start);
            }
        }
    }
    if sheet.album_artist.is_empty() {
        sheet.album_artist = sheet
            .tracks
            .first()
            .map(|t| t.artist.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown Artist".into());
    }
    Ok(sheet)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_file_album_cue_with_flac_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("Dark Side.flac");
        fs::write(&audio, b"dummy").unwrap();
        let cue = dir.path().join("Dark Side.cue");
        let text = r#"REM GENRE "Progressive Rock"
REM DATE 1973
REM DISCNUMBER 1
CATALOG 0077774600125
PERFORMER "Pink Floyd"
TITLE "The Dark Side of the Moon"
FILE "Dark Side.wav" WAVE
  TRACK 01 AUDIO
    TITLE "Speak to Me"
    PERFORMER "Pink Floyd"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "Breathe (In the Air)"
    INDEX 00 01:05:30
    INDEX 01 01:07:37
  TRACK 03 AUDIO
    TITLE "On the Run"
    INDEX 01 03:54:00
"#;
        let sheet = parse_cue_str(&cue, text).unwrap();
        assert_eq!(sheet.album, "The Dark Side of the Moon");
        assert_eq!(sheet.album_artist, "Pink Floyd");
        assert_eq!(sheet.genre, "Progressive Rock");
        assert_eq!(sheet.year, Some(1973));
        assert_eq!(sheet.tracks.len(), 3);
        assert_eq!(sheet.tracks[0].audio_file, audio);
        assert_eq!(sheet.tracks[0].start_secs, 0.0);
        assert!((sheet.tracks[0].end_secs.unwrap() - (67.0 + 37.0 / 75.0)).abs() < 1e-6);
        assert_eq!(sheet.tracks[1].artist, "Pink Floyd");
        assert_eq!(sheet.tracks[2].end_secs, None);

        let vpath = virtual_track_path(&cue, 2);
        assert_eq!(split_virtual_track_path(&vpath), Some((cue, 2)));
    }
}
