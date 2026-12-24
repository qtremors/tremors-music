// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Song {
    pub id: i64,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub year: Option<u32>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub duration: f64,
    pub cover: Option<PathBuf>,
    pub favorite: bool,
    pub play_count: u32,
    pub added_at: i64,
    pub last_played: Option<i64>,
    pub details: TrackDetails,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TrackDetails {
    pub file_size: u64,
    pub modified_ns: u64,
    pub sidecar_modified_ns: u64,
    pub folder_art_stamp: u64,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    pub bit_depth: Option<u8>,
    pub format: String,
    pub lyrics: String,
    pub tags: std::collections::BTreeMap<String, String>,
    pub composer: String,
    pub label: String,
    pub catalog_number: String,
    pub is_dsd: bool,
    pub dsd_rate: Option<u32>,
    pub cue_audio_path: Option<PathBuf>,
    pub cue_start_secs: Option<f64>,
    pub cue_end_secs: Option<f64>,
}

/// Split multi-value tag strings (`A; B`, `A / B`, `A, B` when semicolon/slash used) into trimmed distinct names.
pub fn split_multi_value(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let sep_split: Vec<&str> = if trimmed.contains(';') {
        trimmed.split(';').collect()
    } else if trimmed.contains(" / ") {
        trimmed.split(" / ").collect()
    } else {
        vec![trimmed]
    };
    let mut out = Vec::new();
    for part in sep_split {
        let cleaned = part.trim();
        if !cleaned.is_empty()
            && !out
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(cleaned))
        {
            out.push(cleaned.to_owned());
        }
    }
    if out.is_empty() {
        out.push(trimmed.to_owned());
    }
    out
}

impl Song {
    /// Actual local audio file on disk (resolves CUE virtual track paths to their backing file).
    pub fn audio_path(&self) -> &Path {
        self.details
            .cue_audio_path
            .as_deref()
            .unwrap_or(self.path.as_path())
    }

    /// Whether this track was opened from a file the library does not have. Such tracks can only
    /// be played: they cannot be favorites, join playlists, or count as listened.
    pub fn is_outside(&self) -> bool {
        self.id < 0
    }

    pub fn is_cue_track(&self) -> bool {
        self.details.cue_audio_path.is_some()
    }

    pub fn is_lossless(&self) -> bool {
        if self.details.is_dsd {
            return true;
        }
        // CUE tracks carry their backing codec, such as `FLAC · CUE`.
        let codec = self.details.format.split(" · ").next().unwrap_or_default();
        matches!(
            codec.to_ascii_uppercase().as_str(),
            "FLAC"
                | "ALAC"
                | "WAV"
                | "AIFF"
                | "AIF"
                | "AIFC"
                | "WV"
                | "WAVPACK"
                | "APE"
                | "CAF"
                | "DSD64"
                | "DSD128"
                | "DSD256"
                | "DSD512"
                | "DSF"
                | "DFF"
                | "PCM"
        )
    }

    pub fn is_hires(&self) -> bool {
        self.details.is_dsd
            || (self.is_lossless()
                && (self.details.sample_rate.is_some_and(|r| r > 48_000)
                    || self.details.bit_depth.is_some_and(|b| b >= 24)))
    }

    /// Compact technical format badge for tables and album heroes (`FLAC 24/96`, `DSD64`, `OPUS`).
    pub fn format_badge(&self) -> String {
        let fmt = if self.details.format.is_empty() {
            "AUDIO"
        } else {
            self.details.format.as_str()
        };
        if self.details.is_dsd {
            return fmt.to_owned();
        }
        let rate_part = self.details.sample_rate.map(|r| {
            if r % 1000 == 0 {
                format!("{}k", r / 1000)
            } else {
                format!("{:.1}k", r as f64 / 1000.0)
            }
        });
        match (self.details.bit_depth, rate_part) {
            (Some(bits), Some(rate)) if self.is_lossless() => format!("{fmt} {bits}/{rate}"),
            (_, Some(rate)) => format!("{fmt} {rate}"),
            _ => fmt.to_owned(),
        }
    }

    pub fn split_artists(&self) -> Vec<String> {
        let mut names = split_multi_value(&self.artist);
        for aa in split_multi_value(&self.album_artist) {
            if !names
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&aa))
            {
                names.push(aa);
            }
        }
        if names.is_empty() {
            names.push("Unknown Artist".into());
        }
        names
    }

    pub fn split_genres(&self) -> Vec<String> {
        split_multi_value(&self.genre)
    }

    pub fn matches(&self, query: &str) -> bool {
        self.matches_words(&crate::text::Words::new(query))
    }

    /// Match words prepared once for a whole library pass.
    pub fn matches_words(&self, words: &crate::text::Words) -> bool {
        words.is_empty()
            || words.matches(&[
                &self.title,
                &self.artist,
                &self.album_artist,
                &self.album,
                &self.genre,
                &self.details.composer,
                &self.details.format,
            ])
    }

    /// Whether this track is credited to an artist, directly or through its album.
    pub fn has_artist(&self, artist: &str) -> bool {
        let lower = artist.to_lowercase();
        (artist == "Unknown Artist"
            || crate::text::contains_lowercase(&self.artist, &lower)
            || crate::text::contains_lowercase(&self.album_artist, &lower))
            && self
                .split_artists()
                .iter()
                .any(|name| name.eq_ignore_ascii_case(artist))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlaylistEntry {
    pub id: i64,
    pub song_id: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub entries: Vec<PlaylistEntry>,
}

/// Library state handed to the interface. Songs are shared, so an update that touches one track
/// costs one new allocation instead of a copy of the library.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub songs: Vec<Arc<Song>>,
    pub roots: Vec<PathBuf>,
    pub playlists: Vec<Playlist>,
    pub preferences: crate::settings::Preferences,
    pub session: crate::queue::QueueState,
    pub artwork: std::collections::BTreeMap<String, PathBuf>,
    /// Counts and shelves derived from the fields above. Filled in by the library worker.
    pub overview: crate::browsing::Overview,
}

impl Snapshot {
    /// Whether browsing this snapshot shows the same music as another one. Songs are compared by
    /// identity because the library worker reuses the allocation of every unchanged track.
    pub fn same_library(&self, other: &Self) -> bool {
        self.songs.len() == other.songs.len()
            && self
                .songs
                .iter()
                .zip(&other.songs)
                .all(|(a, b)| Arc::ptr_eq(a, b))
            && self.playlists == other.playlists
            && self.roots == other.roots
            && self.artwork == other.artwork
    }
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn duration_label(seconds: f64) -> String {
    let seconds = seconds.max(0.) as u64;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

/// Length of a whole collection, such as `42 min`, `3 h 20 min`, or `23 days 3 h`.
pub fn total_label(seconds: f64) -> String {
    let minutes = (seconds.max(0.) / 60.).round() as usize;
    let (hours, days) = (minutes / 60, minutes / 1440);
    if minutes == 0 {
        format!("{} s", seconds.max(0.).round())
    } else if hours == 0 {
        format!("{minutes} min")
    } else if days == 0 {
        format!("{hours} h {} min", minutes % 60)
    } else {
        format!("{} {} h", count_label(days, "day"), hours % 24)
    }
}

/// Format the regular plurals used by library collection labels.
pub fn count_label(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

/// The end of a message about a finished operation: nothing, or `, 2 warnings`.
pub fn warning_suffix(count: usize) -> String {
    match count {
        0 => String::new(),
        _ => format!(", {}", count_label(count, "warning")),
    }
}

#[cfg(test)]
mod tests {
    use super::{total_label, warning_suffix};

    #[test]
    fn warnings_are_only_mentioned_when_there_are_any() {
        assert_eq!(warning_suffix(0), "");
        assert_eq!(warning_suffix(1), ", 1 warning");
        assert_eq!(warning_suffix(3), ", 3 warnings");
    }

    #[test]
    fn totals_use_the_two_largest_units() {
        for (seconds, label) in [
            (0., "0 s"),
            (20., "20 s"),
            (2520., "42 min"),
            (12_000., "3 h 20 min"),
            (2_000_000., "23 days 3 h"),
        ] {
            assert_eq!(total_label(seconds), label);
        }
    }
}
