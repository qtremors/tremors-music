// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Turn files chosen outside the app into something to play, whether or not the library has them.

use crate::{
    model::{Snapshot, Song},
    playlist_file, scanner,
    text::natural_key,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

#[derive(Debug, Default)]
pub struct Opened {
    pub songs: Vec<Arc<Song>>,
    /// Files that could not be read, or hold no music.
    pub failed: Vec<PathBuf>,
}

impl Opened {
    pub fn outside(&self) -> usize {
        self.songs.iter().filter(|song| song.is_outside()).count()
    }
}

/// Identify a track that is not in the library. The same file always gets the same negative id,
/// which no library track has.
fn outside_id(path: &Path) -> i64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hash);
    -((hash.finish() >> 2) as i64) - 1
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extensions
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

struct Reader<'a> {
    /// Library tracks by the file they come from. A CUE sheet and its audio lead to each track.
    known: HashMap<PathBuf, Vec<&'a Arc<Song>>>,
    snapshot: &'a Snapshot,
    covers: &'a Path,
    opened: Opened,
}

impl Reader<'_> {
    fn add_outside(&mut self, songs: impl IntoIterator<Item = Song>) {
        self.opened.songs.extend(songs.into_iter().map(|mut song| {
            song.id = outside_id(&song.path);
            Arc::new(song)
        }));
    }

    fn file(&mut self, path: &Path) {
        // The library stores resolved paths.
        let path = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(songs) = self.known.get(&path) {
            let mut songs: Vec<_> = songs.iter().map(|song| Arc::clone(song)).collect();
            songs.sort_by_key(|song| song.track);
            self.opened.songs.extend(songs);
            return;
        }
        let read = if has_extension(&path, &["cue"]) {
            scanner::read_cue_sheet(&path, self.covers)
        } else if scanner::supported(&path) {
            scanner::read_song_safely(&path, self.covers).map(|song| vec![song])
        } else {
            self.opened.failed.push(path);
            return;
        };
        match read {
            Ok(songs) if !songs.is_empty() => self.add_outside(songs),
            Ok(_) => self.opened.failed.push(path),
            Err(error) => {
                log::warn!("Could not open {}: {error:#}", path.display());
                self.opened.failed.push(path);
            }
        }
    }

    fn folder(&mut self, path: &Path) {
        let folder = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let existing: Vec<_> = self
            .snapshot
            .songs
            .iter()
            .filter(|song| song.path.starts_with(&folder))
            .cloned()
            .collect();
        // Reads in parallel and handles CUE sheets like the library does.
        let found = scanner::scan_cached(
            &folder,
            self.covers,
            &AtomicBool::new(false),
            &existing,
            |_| {},
        );
        let new = match found {
            Ok(found) => found.songs,
            Err(error) => {
                log::warn!("Could not open {}: {error:#}", folder.display());
                Vec::new()
            }
        };
        let by_path: HashMap<_, _> = existing.iter().map(|song| (&song.path, song.id)).collect();
        let mut songs: Vec<Arc<Song>> = new
            .into_iter()
            // Changed files keep their place in the library until its next scan.
            .filter(|song| !by_path.contains_key(&song.path))
            .map(|mut song| {
                song.id = outside_id(&song.path);
                Arc::new(song)
            })
            .chain(existing.iter().cloned())
            .collect();
        songs.sort_by_cached_key(|song| natural_key(&song.path.to_string_lossy()));
        if songs.is_empty() {
            self.opened.failed.push(folder);
        }
        self.opened.songs.extend(songs);
    }

    fn playlist(&mut self, path: &Path) {
        match playlist_file::read(path) {
            Ok(playlist) => {
                for path in playlist.paths {
                    self.file(&path);
                }
            }
            Err(error) => {
                log::warn!("Could not open {}: {error:#}", path.display());
                self.opened.failed.push(path.to_path_buf());
            }
        }
    }
}

/// Read files, folders, and playlists in the order given. Tracks the library has are reused, and
/// others are read from disk without being added to it.
pub fn open(paths: &[PathBuf], snapshot: &Snapshot, covers: &Path) -> Opened {
    let mut known: HashMap<PathBuf, Vec<&Arc<Song>>> = HashMap::new();
    for song in &snapshot.songs {
        known
            .entry(song.audio_path().to_path_buf())
            .or_default()
            .push(song);
        if let Some((sheet, _)) = song
            .is_cue_track()
            .then(|| crate::cue::split_virtual_track_path(&song.path))
            .flatten()
        {
            known.entry(sheet).or_default().push(song);
        }
    }
    let mut reader = Reader {
        known,
        snapshot,
        covers,
        opened: Opened::default(),
    };
    for path in paths {
        if path.is_dir() {
            reader.folder(path);
        } else if has_extension(path, &["m3u", "m3u8"]) {
            reader.playlist(path);
        } else {
            reader.file(path);
        }
    }
    reader.opened
}
