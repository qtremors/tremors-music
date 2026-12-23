// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Page-specific empty states and virtualized collection galleries and tables.

use super::*;

impl MusicApp {
    pub(in crate::ui) fn render_content(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if matches!(self.page, Page::LyricsEditor(_)) {
            return self.render_lyric_editor(window, cx);
        }
        if matches!(self.page, Page::Metadata(_)) {
            return self.render_metadata(cx);
        }
        if matches!(self.page, Page::BatchMetadata(_)) {
            return self.render_batch_metadata(cx);
        }
        if self.page == Page::Settings {
            return self.render_settings(cx);
        }
        if self.page == Page::Lyrics {
            return self.render_lyrics(cx);
        }
        if self.page == Page::Folders {
            return self.render_folders(cx);
        }
        if self.page == Page::Listening && self.initialized {
            return self.render_listening(window, cx);
        }
        if self.snapshot.songs.is_empty()
            && !matches!(
                self.page,
                Page::Playlists | Page::Playlist(_) | Page::SmartPlaylist(_)
            )
        {
            if !self.snapshot.roots.is_empty()
                && (self.preferences.minimum_duration > 0
                    || !self.preferences.excluded_folders.is_empty())
            {
                return self.render_empty(
                    "No tracks match your filters",
                    "Change the duration or excluded folders in Music folders.",
                    IconName::Folder,
                    false,
                    cx,
                );
            }
            return self.render_empty(
                "Your music belongs here",
                "Add a local music folder — FLAC, ALAC, WAV, AIFF, WavPack, APE, DSD, Opus, MP3, M4A, and CUE sheets all work offline.",
                IconName::Music,
                true,
                cx,
            );
        }
        if self.page == Page::Home {
            return self.render_home(window, cx);
        }
        if self.page == Page::CheckUp {
            return self.render_checkup(window, cx);
        }
        if self.page == Page::Search && self.query.trim().is_empty() {
            return self.render_search_start(window, cx);
        }
        if self.rows.is_empty() {
            let (title, description, icon) = match self.page {
                Page::Favorites => (
                    "A little love goes a long way",
                    "Use the heart beside a song to keep it in your favorites.",
                    IconName::Heart,
                ),
                Page::Queue => (
                    "Your queue is clear",
                    "Play an album or add tracks to your queue. They will appear here.",
                    IconName::ListMusic,
                ),
                Page::Playlists => (
                    "Make something your own",
                    "Create a playlist, then add songs using a track's menu.",
                    IconName::ListMusic,
                ),
                Page::Playlist(_) => (
                    "Your next great mix starts here",
                    "Browse Songs and use a track's menu to add it to this playlist.",
                    IconName::ListMusic,
                ),
                Page::SmartPlaylist(_) => (
                    "No tracks match this smart mix",
                    "Add matching audio files or adjust your smart mix query criteria.",
                    IconName::AudioLines,
                ),
                Page::Issue(_) => (
                    "All clear",
                    "No track needs this kind of attention any more.",
                    IconName::Check,
                ),
                Page::RecentlyPlayed => (
                    "Nothing played yet",
                    "Play something from your library to find it here.",
                    IconName::Clock,
                ),
                Page::MostPlayed => (
                    "Your favorites are taking shape",
                    "Listen to your library and your most played songs will appear here.",
                    IconName::TrendingUp,
                ),
                Page::Search => (
                    "No matches in your library",
                    "Try another song, album, artist, or query like format:flac, hires:true, rate>=96000.",
                    IconName::Search,
                ),
                _ => (
                    "Nothing here yet",
                    "Add more music or explore another part of your collection.",
                    IconName::Music,
                ),
            };
            return self.render_empty(title, description, icon, false, cx);
        }
        let artist_gallery = matches!(self.page, Page::Artist(_)) && self.show_artist_albums;
        if artist_gallery
            || matches!(
                self.page,
                Page::Albums | Page::Artists | Page::Genres | Page::Playlists
            )
        {
            let view = cx.entity().downgrade();
            let columns = self.gallery_columns;
            let drawer_w = self.drawer_width();
            let gallery = uniform_list(
                "gallery",
                if artist_gallery {
                    self.artist_collections.len()
                } else {
                    self.rows.len()
                }
                .div_ceil(columns),
                move |range, window, cx| {
                    let width = ((f32::from(window.viewport_size().width)
                        - columns::SIDEBAR_WIDTH
                        - drawer_w
                        - 64.
                        - (columns - 1) as f32 * 12.)
                        / columns as f32)
                        .max(100.);
                    view.update(cx, |this, cx| {
                        range
                            .map(|row| {
                                let mut strip =
                                    div().w_full().h(px(width + 60.)).px_6().flex().gap_3();
                                for col in 0..columns {
                                    let index = row * columns + col;
                                    strip = strip.child(
                                        if artist_gallery && index < this.artist_collections.len() {
                                            this.render_collection_card(
                                                this.artist_collections[index].clone(),
                                                format!("artist-album-{index}"),
                                                scrolling::FocusTarget::Gallery(index),
                                                window,
                                                cx,
                                            )
                                        } else if !artist_gallery && index < this.rows.len() {
                                            this.render_card(index, window, cx)
                                        } else {
                                            div().flex_1().min_w_0().p_2().into_any_element()
                                        },
                                    );
                                }
                                strip.into_any_element()
                            })
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
                },
            )
            .track_scroll(&self.gallery_scroll)
            .flex_1()
            .min_h_0()
            .w_full();
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .child(gallery)
                .child(Scrollbar::vertical(&self.gallery_scroll))
                .into_any_element()
        } else {
            let palette = self.studio_palette();
            let view = cx.entity().downgrade();
            let list = uniform_list("music-list", self.rows.len(), move |range, window, cx| {
                view.update(cx, |this, cx| {
                    range
                        .map(|i| this.render_row(i, window, cx))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
            })
            .track_scroll(&self.table_scroll)
            .flex_1()
            .min_h_0()
            .w_full();
            let mut body = div().flex_1().min_h_0().flex().flex_col().px_8().pb_4();
            if self.selection_mode {
                body = body.child(self.render_selection(cx));
            }
            if !matches!(
                self.page,
                Page::Search | Page::Folder(_) | Page::FolderBrowser
            ) {
                let table = self.table_columns(window);
                let cell = |width: f32| div().w(px(width)).flex_shrink_0();
                body = body.child(
                    div()
                        .h(px(34.))
                        .flex_shrink_0()
                        .px_3()
                        .mb_1()
                        .flex()
                        .items_center()
                        .gap_3()
                        .border_b_1()
                        .border_color(palette.hairline)
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(cx.theme().muted_foreground.opacity(0.8))
                        .when(self.selection_mode, |d| {
                            d.child(div().w(px(16.)).flex_shrink_0())
                        })
                        .child(cell(columns::NUMBER).text_center().child("#"))
                        .when(self.preferences.show_artwork, |d| {
                            d.child(cell(columns::ARTWORK))
                        })
                        .child(div().flex_1().min_w_0().truncate().child("TITLE"))
                        .when_some(table.details, |d, (artist, album)| {
                            d.child(cell(artist).child("ARTIST"))
                                .child(cell(album).child("ALBUM"))
                        })
                        .when(table.format, |d| {
                            d.child(cell(columns::FORMAT).text_right().child("FORMAT"))
                        })
                        .child(cell(columns::TIME).text_right().child("TIME"))
                        .child(cell(table.actions)),
                );
            }
            body.child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(list)
                    .child(Scrollbar::vertical(&self.table_scroll)),
            )
            .into_any_element()
        }
    }

    pub(in crate::ui) fn render_empty(
        &self,
        title: &str,
        description: &str,
        icon: IconName,
        add_folder: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.studio_palette();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .p_6()
            .child(
                div()
                    .size(px(80.))
                    .rounded_2xl()
                    .bg(palette.card)
                    .border_1()
                    .border_color(palette.hairline)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(icon).size_10().text_color(cx.theme().primary)),
            )
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .child(title.to_owned()),
            )
            .child(
                div()
                    .max_w(px(440.))
                    .text_sm()
                    .text_center()
                    .text_color(cx.theme().muted_foreground)
                    .child(description.to_owned()),
            )
            .when(add_folder, |d| {
                d.child(
                    Button::new("empty-add-folder")
                        .primary()
                        .rounded_full()
                        .px_5()
                        .label("Add music folder")
                        .icon(Icon::new(IconName::Plus))
                        .disabled(self.picking_folder || self.scanning)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pick_folder();
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }
}
