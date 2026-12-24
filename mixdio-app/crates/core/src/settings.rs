// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use crate::views::{Column, PageView, SortKey, ViewKind, Views};
use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub light_theme: bool,
    pub oled_theme: bool,
    /// Switch between light and dark with the operating system.
    pub follow_system: bool,
    pub reduce_motion: bool,
    /// Show the time left instead of the length of the playing track.
    pub show_remaining: bool,
    /// Sidebar sections folded to their heading.
    pub fold_playlists: bool,
    pub fold_mixes: bool,
    pub excluded_folders: Vec<PathBuf>,
    pub minimum_duration: u32,
    pub accent: String,
    pub show_artwork: bool,
    pub watch_folders: bool,
    pub replay_gain: bool,
    pub album_replay_gain: bool,
    pub gapless: bool,
    /// Continue with similar music when the queue runs out.
    pub autoplay: bool,
    /// Keep playing in the notification area when the window is closed.
    pub close_to_tray: bool,
    /// Keep play counts and listening history.
    pub remember_listening: bool,
    pub playback_speed: f32,
    pub audio_effects: crate::playback::effects::Effects,
    pub output_device: Option<String>,
    #[cfg(any(windows, target_os = "linux"))]
    pub output_mode: crate::playback::output::OutputMode,
    pub resampler_quality: crate::playback::resampler::ResamplerQuality,
    pub smart_playlists: Vec<crate::smart::SmartPlaylist>,
    pub lyric_offsets: std::collections::BTreeMap<PathBuf, i32>,
    /// Layout and order of each kind of page.
    pub views: Views,
    /// Optional columns shown in track lists.
    #[serde(deserialize_with = "crate::views::lenient_columns")]
    pub columns: Vec<Column>,
    /// Orders saved by versions that kept one for all songs and one for albums.
    #[doc(hidden)]
    #[serde(flatten, skip_serializing)]
    pub older: OlderSorts,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
#[doc(hidden)]
pub struct OlderSorts {
    sort: Option<SortKey>,
    descending: bool,
    album_sort: Option<SortKey>,
    albums_descending: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            volume: 0.7,
            shuffle: false,
            repeat: RepeatMode::Off,
            light_theme: false,
            oled_theme: false,
            follow_system: false,
            show_remaining: false,
            fold_playlists: false,
            fold_mixes: false,
            reduce_motion: false,
            excluded_folders: Vec::new(),
            minimum_duration: 0,
            accent: "Red".into(),
            show_artwork: true,
            watch_folders: true,
            replay_gain: false,
            album_replay_gain: false,
            gapless: true,
            autoplay: false,
            close_to_tray: false,
            remember_listening: true,
            playback_speed: 1.,
            audio_effects: Default::default(),
            output_device: None,
            #[cfg(any(windows, target_os = "linux"))]
            output_mode: crate::playback::output::OutputMode::Shared,
            resampler_quality: crate::playback::resampler::ResamplerQuality::High,
            smart_playlists: Vec::new(),
            lyric_offsets: Default::default(),
            views: Views::default(),
            columns: Column::DEFAULT.to_vec(),
            older: OlderSorts::default(),
        }
    }
}

impl Preferences {
    pub fn normalize_excluded_folder(path: &std::path::Path) -> Option<PathBuf> {
        if path.as_os_str().is_empty() {
            return None;
        }
        Some(dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()))
    }

    pub fn sanitized(mut self) -> Self {
        let mut unique = Vec::new();
        for folder in self.excluded_folders {
            if let Some(normalized) = Self::normalize_excluded_folder(&folder)
                && !unique
                    .iter()
                    .any(|existing: &PathBuf| path_eq(existing, &normalized))
            {
                unique.push(normalized);
            }
        }
        self.excluded_folders = unique;
        for offset in self.lyric_offsets.values_mut() {
            *offset = (*offset).clamp(-10_000, 10_000);
        }
        self.adopt_older_sorts();
        self
    }

    pub fn view(&self, kind: ViewKind) -> PageView {
        self.views.get(kind)
    }

    /// Carry over the orders chosen before each page had its own.
    pub(crate) fn adopt_older_sorts(&mut self) {
        let older = std::mem::take(&mut self.older);
        if !self.views.is_empty() {
            return;
        }
        let mut adopt = |kinds: &[ViewKind], sort: Option<SortKey>, descending| {
            for kind in kinds {
                if let Some(sort) = sort {
                    let layout = kind.default_view().layout;
                    self.views.set(
                        *kind,
                        PageView {
                            layout,
                            sort,
                            descending,
                        },
                    );
                }
            }
        };
        adopt(
            &[
                ViewKind::Songs,
                ViewKind::Favorites,
                ViewKind::ArtistSongs,
                ViewKind::Genre,
                ViewKind::Folder,
            ],
            older.sort,
            older.descending,
        );
        adopt(
            &[ViewKind::Albums],
            older.album_sort,
            older.albums_descending,
        );
    }

    pub fn is_path_excluded(&self, path: &std::path::Path) -> bool {
        self.filter().excludes(path)
    }

    /// Resolve the exclusion rules once, before checking many paths.
    pub fn filter(&self) -> LibraryFilter {
        let mut folders = Vec::new();
        for folder in &self.excluded_folders {
            if folder.as_os_str().is_empty() {
                continue;
            }
            // Handle symlinked exclusion paths stored before canonicalization.
            if let Ok(canonical) = dunce::canonicalize(folder)
                && canonical != *folder
            {
                folders.push(canonical);
            }
            folders.push(folder.clone());
        }
        LibraryFilter {
            folders,
            minimum_duration: f64::from(self.minimum_duration),
        }
    }

    pub fn includes(&self, song: &crate::model::Song) -> bool {
        self.filter().includes(song)
    }

    /// Whether both sets of preferences show the same tracks.
    pub fn same_filter(&self, other: &Self) -> bool {
        self.minimum_duration == other.minimum_duration
            && self.excluded_folders == other.excluded_folders
    }
}

/// Resolved library filter rules.
pub struct LibraryFilter {
    folders: Vec<PathBuf>,
    minimum_duration: f64,
}

impl LibraryFilter {
    pub fn excludes(&self, path: &std::path::Path) -> bool {
        self.folders
            .iter()
            .any(|folder| path_starts_with(path, folder))
    }

    pub fn includes(&self, song: &crate::model::Song) -> bool {
        song.duration >= self.minimum_duration && !self.excludes(&song.path)
    }
}

fn path_eq(a: &std::path::Path, b: &std::path::Path) -> bool {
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

pub(crate) fn path_starts_with(path: &std::path::Path, prefix: &std::path::Path) -> bool {
    if prefix.as_os_str().is_empty() {
        return false;
    }
    #[cfg(windows)]
    {
        let mut p = path.components();
        for pre in prefix.components() {
            let Some(cur) = p.next() else {
                return false;
            };
            if !cur
                .as_os_str()
                .to_string_lossy()
                .eq_ignore_ascii_case(&pre.as_os_str().to_string_lossy())
            {
                return false;
            }
        }
        true
    }
    #[cfg(not(windows))]
    {
        path.starts_with(prefix)
    }
}

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub data: PathBuf,
    pub database: PathBuf,
    pub covers: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Result<Self> {
        let data = if let Some(path) = std::env::var_os("MIXDIO_DATA_DIR")
            .filter(|v| !v.is_empty())
            .or_else(|| std::env::var_os("TREMORS_DATA_DIR").filter(|v| !v.is_empty()))
        {
            PathBuf::from(path)
        } else {
            ProjectDirs::from("com", "Tremors", "Mixdio")
                .context("Cannot locate the local application data directory")?
                .data_local_dir()
                .to_path_buf()
        };
        Self::at(data)
    }

    pub fn at(data: PathBuf) -> Result<Self> {
        let covers = data.join("covers");
        std::fs::create_dir_all(&covers)
            .with_context(|| format!("Cannot create {}", covers.display()))?;
        Ok(Self {
            database: data.join("library.sqlite3"),
            covers,
            data,
        })
    }
}
