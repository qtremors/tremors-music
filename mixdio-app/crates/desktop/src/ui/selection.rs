// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Song selection is scoped to a page; actions keep its visible order.
use super::*;
impl MusicApp {
    fn selected_tracks(&self) -> Vec<Arc<Song>> {
        let mut seen = std::collections::HashSet::new();
        self.rows
            .iter()
            .filter_map(|row| match row {
                Row::Song { song, .. }
                    if self.selected_songs.contains(&song.id) && seen.insert(song.id) =>
                {
                    Some(Arc::clone(song))
                }
                _ => None,
            })
            .collect()
    }

    pub(in crate::ui) fn render_selection(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let songs = self.selected_tracks();
        let ids: Vec<_> = songs.iter().map(|s| s.id).collect();
        let favorites = ids.clone();
        let unfavorites = ids.clone();
        let batch_ids = ids.clone();
        let rg_ids = ids.clone();
        let disabled = songs.is_empty();
        div()
            .flex_shrink_0()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .px_4()
            .py_2()
            .mb_3()
            .rounded_2xl()
            .bg(palette.card)
            .border_1()
            .border_color(palette.hairline)
            .child(
                Button::new("select-all")
                    .ghost()
                    .small()
                    .rounded_full()
                    .label("Select all")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.selected_songs = this.visible_songs().iter().map(|s| s.id).collect();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("select-none")
                    .ghost()
                    .small()
                    .rounded_full()
                    .label("Clear")
                    .disabled(disabled)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.selected_songs.clear();
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .px_3()
                    .py(px(2.))
                    .rounded_full()
                    .bg(cx.theme().primary.opacity(0.16))
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(cx.theme().primary)
                    .child(format!("{} selected", ids.len())),
            )
            .child(div().flex_1())
            .child(
                Button::new("queue-selected")
                    .small()
                    .rounded_full()
                    .label("Queue")
                    .disabled(disabled)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        for song in &songs {
                            this.queue.append(song.clone());
                        }
                        this.persist_queue();
                        this.queue_changed();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("playlist-selected")
                    .small()
                    .rounded_full()
                    .label("Add to playlist")
                    .disabled(disabled)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_overlay(Overlay::AddManyToPlaylist(ids.clone()), window, cx);
                        cx.notify();
                    })),
            )
            .child(
                Button::new("batch-edit-selected")
                    .small()
                    .rounded_full()
                    .label("Batch edit tags")
                    .disabled(disabled)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigate(Page::BatchMetadata(batch_ids.clone()), window, cx);
                    })),
            )
            .child(
                Button::new("rg-scan-selected")
                    .small()
                    .rounded_full()
                    .label("Scan ReplayGain")
                    .disabled(disabled || self.scanning)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.library.cancel.store(false, Ordering::Relaxed);
                        this.status = "Scanning ReplayGain (EBU R128)…".into();
                        this.send_library(LibraryCommand::ScanReplayGain {
                            song_ids: rg_ids.clone(),
                            album_mode: true,
                        });
                        cx.notify();
                    })),
            )
            .child(
                Button::new("favorite-selected")
                    .ghost()
                    .small()
                    .rounded_full()
                    .label("Favorite")
                    .disabled(disabled)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send_library(LibraryCommand::SetFavorites(favorites.clone(), true));
                        cx.notify();
                    })),
            )
            .child(
                Button::new("unfavorite-selected")
                    .ghost()
                    .small()
                    .rounded_full()
                    .label("Unfavorite")
                    .disabled(disabled)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send_library(LibraryCommand::SetFavorites(unfavorites.clone(), false));
                        cx.notify();
                    })),
            )
            .into_any_element()
    }
}
