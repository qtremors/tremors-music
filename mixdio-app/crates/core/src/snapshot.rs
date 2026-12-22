// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Incremental library snapshots. Reading every track back after a favorite or a volume change is
//! far more work than the change itself, so each command names what it touched.

use crate::{
    browsing::Overview,
    library::Library,
    model::{Snapshot, Song},
};
use anyhow::Result;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// The part of the library a command may have changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Listening history or favorites of these tracks.
    Songs(Vec<i64>),
    /// Playlists, artwork overrides, or roots, but no tracks.
    Curation,
    Preferences,
    Everything,
}

/// Read a complete snapshot and prepare its derived data.
pub fn load(library: &Library) -> Result<Snapshot> {
    let mut snapshot = library.snapshot()?;
    snapshot.overview = Overview::new(&snapshot);
    Ok(snapshot)
}

/// Bring a snapshot up to date, sharing every unchanged track with the previous one.
pub fn refresh(library: &Library, previous: &Snapshot, change: &Change) -> Result<Snapshot> {
    let mut next = match change {
        Change::Songs(ids) => {
            let ids: HashSet<_> = ids.iter().copied().collect();
            let mut next = previous.clone();
            for song in &mut next.songs {
                if ids.contains(&song.id) {
                    let Some(updated) = library.get_song(song.id)? else {
                        return refresh(library, previous, &Change::Everything);
                    };
                    *song = Arc::new(updated);
                }
            }
            next
        }
        Change::Curation => library.snapshot_with(previous.songs.clone())?,
        Change::Preferences => {
            let preferences = library.preferences()?;
            if !preferences.same_filter(&previous.preferences) {
                return refresh(library, previous, &Change::Everything);
            }
            // Counts and shelves do not depend on preferences.
            return Ok(Snapshot {
                preferences,
                ..previous.clone()
            });
        }
        Change::Everything => {
            let mut next = library.snapshot()?;
            let known: HashMap<i64, &Arc<Song>> =
                previous.songs.iter().map(|song| (song.id, song)).collect();
            for song in &mut next.songs {
                if let Some(same) = known.get(&song.id).filter(|old| ***old == *song) {
                    *song = Arc::clone(same);
                }
            }
            next
        }
    };
    next.overview = Overview::new(&next);
    Ok(next)
}
