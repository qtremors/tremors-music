// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Derive visible rows from library snapshots and queue state.

use super::*;

impl MusicApp {
    pub(in crate::ui) fn visible_songs(&self) -> Vec<Arc<Song>> {
        visible_songs(&self.rows)
    }

    /// React to a queue change. Other pages list the library, so only the queue page rebuilds.
    pub(in crate::ui) fn queue_changed(&mut self) {
        if self.page == Page::Queue {
            self.rebuild();
        } else {
            self.sync_preload();
        }
    }

    pub(in crate::ui) fn rebuild(&mut self) {
        self.artist_collections = if let Page::Artist(artist) = &self.page {
            artist_albums(&self.snapshot, artist)
        } else {
            Vec::new()
        };
        self.sync_preload();
        self.rows = build_rows(
            &self.snapshot,
            &self.page,
            &self.query,
            &self.queue,
            &self.preferences,
        );
        self.row_summary = RowSummary::new(&self.rows);
    }
}

/// Totals shown in page headers, computed when rows change rather than on every frame.
#[derive(Default)]
pub(super) struct RowSummary {
    pub count: usize,
    pub duration: f64,
    pub cover: Option<PathBuf>,
    /// Genre, year, and format of the first track.
    pub first: Option<(String, Option<u32>, String)>,
}

impl RowSummary {
    fn new(rows: &[Row]) -> Self {
        let mut summary = Self::default();
        for row in rows {
            let Row::Song { song, .. } = row else {
                continue;
            };
            if summary.first.is_none() {
                summary.first = Some((song.genre.clone(), song.year, song.format_badge()));
            }
            if summary.cover.is_none() {
                summary.cover.clone_from(&song.cover);
            }
            summary.count += 1;
            summary.duration += song.duration;
        }
        summary
    }
}
