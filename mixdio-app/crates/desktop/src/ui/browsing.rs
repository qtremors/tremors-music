// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Derive visible rows from library snapshots and queue state.

use super::*;

impl MusicApp {
    pub(in crate::ui) fn visible_songs(&self) -> Vec<Arc<Song>> {
        visible_songs(&self.rows)
    }

    pub(in crate::ui) fn showing_artist_albums(&self) -> bool {
        matches!(self.page, Page::Artist(_)) && self.show_artist_albums
    }

    pub(in crate::ui) fn view_kind(&self) -> Option<ViewKind> {
        if self.showing_artist_albums() {
            Some(ViewKind::ArtistAlbums)
        } else {
            ViewKind::of(&self.page)
        }
    }

    /// Layout and order of the current page.
    pub(in crate::ui) fn view(&self) -> PageView {
        self.preferences
            .view(self.view_kind().unwrap_or(ViewKind::Songs))
    }

    /// Entries of the current page: an artist's page has albums beside its tracks.
    pub(in crate::ui) fn listed(&self) -> &[Row] {
        if self.showing_artist_albums() {
            &self.artist_collections
        } else {
            &self.rows
        }
    }

    pub(in crate::ui) fn change_view(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut PageView),
    ) {
        let Some(kind) = self.view_kind() else {
            return;
        };
        let mut view = self.preferences.view(kind);
        edit(&mut view);
        self.preferences.views.set(kind, view);
        if view.layout.is_grid() {
            self.selection_mode = false;
            self.selected_songs.clear();
        }
        self.save_preferences_soon();
        // Another order or layout puts something else in this place, so start from the top.
        self.table_scroll = UniformListScrollHandle::new();
        self.gallery_scroll = UniformListScrollHandle::new();
        self.rebuild();
        cx.notify();
    }

    /// Whether dragging and move buttons match the stored order of a playlist or the queue.
    pub(in crate::ui) fn can_reorder(&self) -> bool {
        let view = self.view();
        match self.page {
            Page::Queue => true,
            Page::Playlist(_) => view.sort == SortKey::Default && !view.descending,
            _ => false,
        }
    }

    /// Play every track of a collection in the order its own page would show them.
    pub(in crate::ui) fn play_collection(&mut self, page: &Page, cx: &mut Context<Self>) {
        let songs = visible_songs(&build_rows(
            &self.snapshot,
            page,
            "",
            &self.queue,
            &self.preferences,
        ));
        let songs = if songs.is_empty() {
            // A folder may hold nothing but other folders.
            match page {
                Page::Folder(folder) => self
                    .snapshot
                    .songs
                    .iter()
                    .filter(|song| song.path.starts_with(folder))
                    .cloned()
                    .collect(),
                _ => return,
            }
        } else {
            songs
        };
        self.play_songs(songs, false, cx);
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
            artist_albums(
                &self.snapshot,
                artist,
                self.preferences.view(ViewKind::ArtistAlbums),
            )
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
