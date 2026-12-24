// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Choosing entries of the current list with the pointer or the keyboard. A selection belongs to
//! its page, and survives sorting, filtering, and library updates.

use super::*;
use std::collections::HashSet;

/// Identifies an entry while the list around it changes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Song(i64),
    /// Playlists and the queue can hold a track twice.
    Entry(i64),
    Queued(usize),
    Collection(Page),
}

impl Key {
    fn of(row: &Row) -> Option<Self> {
        Some(match row {
            Row::Song {
                queue_index: Some(index),
                ..
            } => Self::Queued(*index),
            Row::Song {
                entry: Some(entry), ..
            } => Self::Entry(*entry),
            Row::Song { song, .. } => Self::Song(song.id),
            Row::Group { page, .. } => Self::Collection(page.clone()),
            Row::Heading(_) => return None,
        })
    }
}

#[derive(Default)]
pub(super) struct Selection {
    keys: HashSet<Key>,
    /// Entry a range starts from.
    anchor: Option<usize>,
    /// Entry the keyboard is on.
    cursor: Option<usize>,
    /// Whether every entry shows a box, so that plain clicks choose too.
    pub choosing: bool,
}

impl Selection {
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn contains(&self, row: &Row) -> bool {
        !self.keys.is_empty() && Key::of(row).is_some_and(|key| self.keys.contains(&key))
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn only(&mut self, rows: &[Row], index: usize) {
        self.keys.clear();
        self.keys.extend(rows.get(index).and_then(Key::of));
        self.anchor = Some(index);
        self.cursor = Some(index);
    }

    fn toggle(&mut self, rows: &[Row], index: usize) {
        if let Some(key) = rows.get(index).and_then(Key::of)
            && !self.keys.remove(&key)
        {
            self.keys.insert(key);
        }
        self.anchor = Some(index);
        self.cursor = Some(index);
    }

    fn extend_to(&mut self, rows: &[Row], index: usize) {
        let anchor = self
            .anchor
            .unwrap_or(index)
            .min(rows.len().saturating_sub(1));
        let (first, last) = (anchor.min(index), anchor.max(index));
        self.keys.clear();
        if let Some(range) = rows.get(first..=last) {
            self.keys.extend(range.iter().filter_map(Key::of));
        }
        self.anchor = Some(anchor);
        self.cursor = Some(index);
    }

    fn all(&mut self, rows: &[Row]) {
        self.keys = rows.iter().filter_map(Key::of).collect();
    }

    /// Entries that left the list are no longer selected.
    pub fn retain(&mut self, rows: &[Row]) {
        if self.keys.is_empty() {
            return;
        }
        let present: HashSet<_> = rows.iter().filter_map(Key::of).collect();
        self.keys.retain(|key| present.contains(key));
        // Another order puts other entries in the places remembered.
        let first = rows.iter().position(|row| self.contains(row));
        for place in [&mut self.anchor, &mut self.cursor] {
            let kept = place
                .and_then(|index| rows.get(index))
                .and_then(Key::of)
                .is_some_and(|key| self.keys.contains(&key));
            if !kept {
                *place = first;
            }
        }
    }

    /// Next entry in a direction, skipping headings. Stays put at either end.
    fn step(rows: &[Row], from: usize, by: isize) -> usize {
        let mut index = from;
        loop {
            let Some(next) = index
                .checked_add_signed(by)
                .filter(|next| *next < rows.len())
            else {
                return from;
            };
            index = next;
            if !matches!(rows[index], Row::Heading(_)) {
                return index;
            }
        }
    }
}

impl MusicApp {
    /// Change the selection with the current list at hand.
    fn choose<R>(&mut self, change: impl FnOnce(&mut Selection, &[Row]) -> R) -> R {
        let mut selection = std::mem::take(&mut self.selection);
        let result = change(&mut selection, self.listed());
        self.selection = selection;
        result
    }

    /// Handle a click on an entry. Returns whether it chose something, instead of opening it.
    pub(in crate::ui) fn click_entry(
        &mut self,
        index: usize,
        event: &ClickEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let modifiers = event.modifiers();
        cx.notify();
        self.choose(|selection, rows| {
            if modifiers.shift {
                selection.extend_to(rows, index);
            } else if modifiers.secondary() || selection.choosing {
                selection.toggle(rows, index);
            } else {
                if matches!(rows.get(index), Some(Row::Song { .. })) {
                    selection.only(rows, index);
                }
                return false;
            }
            true
        })
    }

    pub(in crate::ui) fn toggle_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        self.choose(|selection, rows| selection.toggle(rows, index));
        cx.notify();
    }

    /// A menu opened on an entry outside the selection is about that entry alone.
    pub(in crate::ui) fn point_at_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        self.choose(|selection, rows| {
            if !rows.get(index).is_some_and(|row| selection.contains(row)) {
                selection.only(rows, index);
            }
        });
        cx.notify();
    }

    pub(in crate::ui) fn select_all(&mut self, cx: &mut Context<Self>) {
        if self.view_kind().is_some() {
            self.choose(|selection, rows| selection.all(rows));
            cx.notify();
        }
    }

    /// Forget selected entries that are no longer listed.
    pub(in crate::ui) fn sync_selection(&mut self) {
        self.choose(|selection, rows| selection.retain(rows));
    }

    /// Move through the list by some entries. Returns whether the page has a list.
    pub(in crate::ui) fn move_cursor(
        &mut self,
        rows_by: isize,
        columns_by: isize,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.view_kind().is_none() || self.listed().is_empty() || self.immersive {
            return false;
        }
        let grid = self.view().layout.is_grid();
        if !grid && rows_by == 0 {
            return false;
        }
        let columns = self.gallery_columns.max(1);
        let by = if grid {
            rows_by * columns as isize + columns_by
        } else {
            rows_by
        };
        let start = self.first_shown(window);
        let index = self.choose(|selection, rows| {
            let index = match selection.cursor {
                // The last line of cards may be shorter than the one above it.
                Some(cursor) if grid && rows_by > 0 && cursor + by as usize >= rows.len() => {
                    let last = rows.len() - 1;
                    if last / columns > cursor / columns {
                        last
                    } else {
                        cursor
                    }
                }
                Some(cursor) => Selection::step(rows, cursor, by),
                None if matches!(rows.get(start), Some(Row::Heading(_))) => {
                    Selection::step(rows, start, 1)
                }
                None => start,
            };
            if extend {
                selection.extend_to(rows, index);
            } else {
                selection.only(rows, index);
            }
            index
        });
        window.focus(&self.focus, cx);
        self.reveal(index, window);
        cx.notify();
        true
    }

    /// Choose a track of the current list and bring it into view.
    pub(in crate::ui) fn choose_song(&mut self, id: i64, cx: &mut Context<Self>) {
        let place = self
            .listed()
            .iter()
            .position(|row| matches!(row, Row::Song { song, .. } if song.id == id));
        if let Some(index) = place {
            self.choose(|selection, rows| selection.only(rows, index));
            self.table_scroll
                .scroll_to_item(index, ScrollStrategy::Center);
            self.gallery_scroll
                .scroll_to_item(index / self.gallery_columns.max(1), ScrollStrategy::Center);
            cx.notify();
        }
    }

    /// Open or play what the keyboard is on.
    pub(in crate::ui) fn activate_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.selection.cursor else {
            return;
        };
        match self.listed().get(index).cloned() {
            Some(Row::Song { queue_index, .. }) => self.play_row(index, queue_index, window, cx),
            Some(Row::Group { page, .. }) => self.navigate(page, window, cx),
            _ => {}
        }
    }

    /// Height of one line of the current list.
    fn line_height(&self, window: &Window) -> f32 {
        let layout = self.view().layout;
        if layout.is_grid() {
            self.grid(window, layout).cell + columns::CARD_TEXT
        } else {
            self.row_height()
        }
    }

    fn list_handle(&self) -> ScrollHandle {
        let list = if self.view().layout.is_grid() {
            &self.gallery_scroll
        } else {
            &self.table_scroll
        };
        list.0.borrow().base_handle.clone()
    }

    /// First entry that is completely visible.
    fn first_shown(&self, window: &Window) -> usize {
        let scrolled = -f32::from(self.list_handle().offset().y);
        let line = (scrolled / self.line_height(window)).ceil().max(0.) as usize;
        let columns = if self.view().layout.is_grid() {
            self.gallery_columns
        } else {
            1
        };
        (line * columns).min(self.listed().len().saturating_sub(1))
    }

    /// Scroll just far enough to show an entry above the dock.
    pub(in crate::ui) fn reveal(&mut self, index: usize, window: &Window) {
        let height = self.line_height(window);
        let line = if self.view().layout.is_grid() {
            index / self.gallery_columns.max(1)
        } else {
            index
        };
        let handle = self.list_handle();
        let view = f32::from(handle.bounds().size.height) - columns::DOCK_SPACE;
        let mut offset = handle.offset();
        let (top, bottom) = (line as f32 * height, (line + 1) as f32 * height);
        let scrolled = -f32::from(offset.y);
        let wanted = if top < scrolled {
            top
        } else if bottom > scrolled + view {
            bottom - view
        } else {
            return;
        };
        offset.y = px(-wanted.max(0.));
        handle.set_offset(offset);
    }

    /// Tracks of everything selected, in the order they are listed.
    pub(in crate::ui) fn selected_songs(&self) -> Vec<Arc<Song>> {
        let mut seen = HashSet::new();
        let mut songs = Vec::new();
        for row in self.listed() {
            if !self.selection.contains(row) {
                continue;
            }
            match row {
                Row::Song {
                    song,
                    entry,
                    queue_index,
                } => {
                    if entry.is_some() || queue_index.is_some() || seen.insert(song.id) {
                        songs.push(Arc::clone(song));
                    }
                }
                Row::Group { page, .. } => {
                    let inside = self.songs_of(page);
                    songs.extend(inside.into_iter().filter(|song| seen.insert(song.id)));
                }
                Row::Heading(_) => {}
            }
        }
        songs
    }

    pub(in crate::ui) fn remove_selected(&mut self) {
        let mut entries = Vec::new();
        let mut queued = Vec::new();
        for row in &self.rows {
            if let Row::Song {
                entry, queue_index, ..
            } = row
                && self.selection.contains(row)
            {
                entries.extend(*entry);
                queued.extend(*queue_index);
            }
        }
        match self.page {
            Page::Playlist(playlist) => self.remove_playlist_entries(playlist, &entries),
            Page::Queue => self.remove_from_queue(&queued),
            _ => return,
        }
        self.selection.clear();
    }

    pub(in crate::ui) fn selection_bar_shown(&self) -> bool {
        self.selection.choosing || self.selection.len() > 1
    }

    /// Floats above the dock, so choosing entries never moves them.
    pub(in crate::ui) fn render_selection_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let nothing = self.selection.len() == 0;
        let button = |id: &'static str, label: &'static str, icon: Icon, act: Act| {
            Button::new(id)
                .ghost()
                .small()
                .rounded_full()
                .icon(icon.size_4())
                .accessibility_label(label)
                .tooltip(label)
                .disabled(nothing)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.act(act.clone(), &Target::Selection, window, cx);
                }))
        };
        let mut bar = div()
            .occlude()
            .h(px(44.))
            .pl_4()
            .pr_2()
            .rounded_full()
            .bg(palette.card_high)
            .border_1()
            .border_color(palette.outline)
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .mr_2()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .child(format!("{} selected", self.selection.len())),
            )
            .child(button(
                "selected-play",
                "Play",
                assets::Solid::Play.icon(),
                Act::Play,
            ))
            .child(button(
                "selected-next",
                "Play next",
                Icon::new(IconName::ListStart),
                Act::PlayNext,
            ))
            .child(button(
                "selected-queue",
                "Add to queue",
                Icon::new(IconName::ListEnd),
                Act::Enqueue,
            ))
            .child(button(
                "selected-playlist",
                "Add to playlist",
                Icon::new(IconName::ListPlus),
                Act::AddToPlaylist,
            ))
            .child(button(
                "selected-favorite",
                "Add to favorites",
                Icon::new(IconName::Heart),
                Act::Favorite(true),
            ));
        if let Some(label) = self.removable_label() {
            bar = bar.child(button(
                "selected-remove",
                label,
                Icon::new(IconName::Minus),
                Act::Remove,
            ));
        }
        bar.child(
            Button::new("selected-more")
                .ghost()
                .small()
                .rounded_full()
                .icon(Icon::new(IconName::Ellipsis).size_4())
                .accessibility_label("More actions")
                .tooltip("More actions")
                .disabled(nothing)
                .dropdown_menu_with_anchor(Anchor::BottomRight, self.selection_menu(cx)),
        )
        .child(div().w(px(1.)).h(px(18.)).mx_1().bg(palette.hairline))
        .child(
            Button::new("select-all")
                .ghost()
                .small()
                .rounded_full()
                .label("All")
                .accessibility_label("Select all")
                .tooltip("Select all · Ctrl+A")
                .on_click(cx.listener(|this, _, _, cx| this.select_all(cx))),
        )
        .child(
            Button::new("selection-done")
                .ghost()
                .small()
                .rounded_full()
                .icon(Icon::new(IconName::X).size_4())
                .accessibility_label("Clear selection")
                .tooltip("Clear selection · Esc")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.selection.clear();
                    cx.notify();
                })),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // The interface toolkit exports a `test` attribute of its own.
    use core::prelude::v1::test;

    fn rows() -> Vec<Row> {
        let song = |id| Row::Song {
            song: Arc::new(Song {
                id,
                ..Default::default()
            }),
            entry: None,
            queue_index: None,
        };
        let mut rows = vec![Row::Heading("Disc 1".into()), song(1), song(2)];
        rows.extend([Row::Heading("Disc 2".into()), song(3), song(4)]);
        rows
    }

    fn chosen(selection: &Selection, rows: &[Row]) -> Vec<usize> {
        (0..rows.len())
            .filter(|index| selection.contains(&rows[*index]))
            .collect()
    }

    #[test]
    fn ranges_grow_and_shrink_around_where_they_started() {
        let rows = rows();
        let mut selection = Selection::default();
        selection.only(&rows, 2);
        selection.extend_to(&rows, 5);
        // Headings in between are not entries.
        assert_eq!(chosen(&selection, &rows), [2, 4, 5]);
        selection.extend_to(&rows, 1);
        assert_eq!(chosen(&selection, &rows), [1, 2]);
        selection.toggle(&rows, 1);
        selection.toggle(&rows, 5);
        assert_eq!(chosen(&selection, &rows), [2, 5]);
    }

    #[test]
    fn stepping_skips_headings_and_stops_at_the_ends() {
        let rows = rows();
        assert_eq!(Selection::step(&rows, 2, 1), 4);
        assert_eq!(Selection::step(&rows, 4, -1), 2);
        assert_eq!(Selection::step(&rows, 1, -1), 1);
        assert_eq!(Selection::step(&rows, 5, 1), 5);
    }

    #[test]
    fn a_selection_follows_its_entries_and_forgets_missing_ones() {
        let mut rows = rows();
        let mut selection = Selection::default();
        selection.all(&rows);
        assert_eq!(selection.len(), 4);
        rows.truncate(3);
        rows.reverse();
        selection.retain(&rows);
        assert_eq!(chosen(&selection, &rows), [0, 1]);
        selection.extend_to(&[], 0);
        assert_eq!(selection.len(), 0);
    }
}
