// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Media keys and the desktop's now-playing display: MPRIS over D-Bus, or Windows media controls.

#[cfg(not(windows))]
mod mpris;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
pub use mpris::{Controls, open};
#[cfg(windows)]
pub use windows::{Controls, open};

use mixdio_core::{model::Song, settings::RepeatMode};

/// A request from the desktop.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Event {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    /// Seconds to move, negative to go back.
    SeekBy(f64),
    SetPosition(f64),
    SetVolume(f64),
    SetShuffle(bool),
    SetRepeat(RepeatMode),
    Raise,
    /// Switch to the mini player.
    #[cfg_attr(not(windows), allow(dead_code))]
    Mini,
    Quit,
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(windows, allow(dead_code))]
pub struct Track {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub number: Option<u32>,
    pub duration: f64,
    pub cover: Option<String>,
}

impl Track {
    pub fn new(song: &Song) -> Self {
        Self {
            id: song.id,
            title: song.title.clone(),
            artist: song.artist.clone(),
            album: song.album.clone(),
            album_artist: song.album_artist.clone(),
            genre: song.genre.clone(),
            number: song.track,
            duration: song.duration.max(0.),
            cover: song.cover.as_deref().and_then(cover_url),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(windows, allow(dead_code))]
pub struct Playback {
    pub playing: bool,
    /// Seconds into the track.
    pub position: f64,
    pub speed: f64,
    pub volume: f64,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub can_go_next: bool,
}

/// Only fields published to the operating system participate in refresh decisions.
pub fn revision(song: &Song) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (
        song.id,
        &song.title,
        &song.artist,
        &song.album,
        &song.album_artist,
        &song.genre,
        song.track,
        &song.cover,
        song.duration.to_bits(),
    )
        .hash(&mut hash);
    hash.finish()
}

fn cover_url(path: &std::path::Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    #[cfg(windows)]
    {
        // souvlaki's Windows SMTC backend strips "file://" and passes the remainder verbatim to
        // WinRT StorageFile::GetFileFromPathAsync, which rejects RFC 8089 "/C:/..." and "%20".
        let raw = path.to_str()?;
        let native = raw.strip_prefix(r"\\?\").unwrap_or(raw);
        Some(format!("file://{native}"))
    }
    #[cfg(not(windows))]
    {
        url::Url::from_file_path(path).ok().map(String::from)
    }
}
