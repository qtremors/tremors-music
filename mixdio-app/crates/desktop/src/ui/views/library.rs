// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Page-specific empty states and virtualized collection galleries and tables.

use super::*;

/// A list's scrollbar that stays clear of the dock floating over the end of the list. Lists inside
/// the page margin move it out to the window's edge, away from their buttons.
fn list_scrollbar(handle: &UniformListScrollHandle) -> Div {
    let base = handle.0.borrow().base_handle.clone();
    // The track is this much shorter than the view, and so is the length it stands for.
    let length = base.max_offset().y + base.bounds().size.height - px(columns::DOCK_SPACE);
    div()
        .absolute()
        .top_0()
        .right_0()
        .bottom(px(columns::DOCK_SPACE))
        .w(px(16.))
        .child(
            Scrollbar::vertical(handle)
                .viewport_from_layout()
                .scroll_size(size(px(16.), length)),
        )
}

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
            return self.render_batch_editor(cx);
        }
        if self.page == Page::Settings {
            return self.render_settings(cx);
        }
        if self.page == Page::Lyrics {
            return self.render_lyrics(window, cx);
        }
        if self.page == Page::Folders {
            return self.render_folders(cx);
        }
        // Nothing is known yet, so do not call the library empty.
        if !self.initialized {
            if !self.library_failed {
                return div().flex_1().into_any_element();
            }
            let description = format!(
                "Your music files are not affected. The library is kept in {}. \
                 Close Mixdio and restart it, or put a copy of that file back.",
                self.paths.database.display()
            );
            return self.render_empty(
                "Your library could not be opened",
                &description,
                IconName::TriangleAlert,
                false,
                cx,
            );
        }
        if self.page == Page::Listening {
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
        if self.listed().is_empty() && !self.filter.trim().is_empty() {
            return self.render_no_matches(cx).into_any_element();
        }
        if self.listed().is_empty() {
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
        if self.view().layout.is_grid() {
            self.render_grid(window, cx)
        } else {
            self.render_table(window, cx)
        }
    }

    fn render_no_matches(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .pb(px(columns::DOCK_SPACE))
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child(format!("Nothing here matches “{}”", self.filter.trim())),
            )
            .child(
                Button::new("clear-filter")
                    .small()
                    .rounded_full()
                    .px_4()
                    .label("Clear filter")
                    .on_click(cx.listener(|this, _, window, cx| this.close_filter(window, cx))),
            )
    }

    fn render_grid(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let grid = self.grid(window, self.view().layout);
        self.gallery_columns = grid.columns;
        let count = self.listed().len();
        let rows = count.div_ceil(grid.columns);
        let height = grid.cell + columns::CARD_TEXT;
        let view = cx.entity().downgrade();
        let gallery = uniform_list("gallery", rows + 1, move |range, window, cx| {
            view.update(cx, |this, cx| {
                this.keep_cells(range.start * grid.columns..range.end * grid.columns, cx);
                range
                    .map(|row| {
                        let strip = div().w_full().h(px(height));
                        if row == rows {
                            return strip.child(this.render_list_end(cx)).into_any_element();
                        }
                        let first = row * grid.columns;
                        strip
                            .px_6()
                            .flex()
                            .gap(px(grid.gap))
                            .children(
                                (first..(first + grid.columns).min(count))
                                    .map(|index| {
                                        this.cell(index, Some(grid.cell), height, window, cx)
                                    })
                                    .collect::<Vec<_>>(),
                            )
                            .into_any_element()
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
        })
        .track_scroll(&self.gallery_scroll)
        .size_full();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(gallery)
            .child(list_scrollbar(&self.gallery_scroll))
            .into_any_element()
    }

    fn render_table(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let height = self.row_height();
        let count = self.listed().len();
        // The dock covers the last rows' worth of space, so the list runs on below them.
        let ending = (columns::DOCK_SPACE / height).ceil() as usize + 1;
        let view = cx.entity().downgrade();
        let list = uniform_list("music-list", count + ending, move |range, window, cx| {
            view.update(cx, |this, cx| {
                this.keep_cells(range.clone(), cx);
                range
                    .map(|index| {
                        if index < count {
                            this.cell(index, None, height, window, cx)
                        } else {
                            div()
                                .w_full()
                                .h(px(height))
                                .when(index == count, |d| d.child(this.render_list_end(cx)))
                                .into_any_element()
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
        })
        .track_scroll(&self.table_scroll)
        .size_full();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px_8()
            .when(self.page != Page::Search, |d| {
                d.child(self.render_headings(window, cx))
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .child(list_scrollbar(&self.table_scroll).right(rems(-2.))),
            )
            .into_any_element()
    }

    /// Closes a list with its totals, in the space kept free for the dock.
    fn render_list_end(&self, cx: &mut Context<Self>) -> AnyElement {
        let songs = self.row_summary.count;
        let text = if self.showing_artist_albums() || songs == 0 {
            let noun = match self.view_kind() {
                Some(ViewKind::Albums | ViewKind::ArtistAlbums) => "album",
                Some(ViewKind::Artists) => "artist",
                Some(ViewKind::Genres) => "genre",
                Some(ViewKind::Playlists) => "playlist",
                _ => "item",
            };
            count_label(self.listed().len(), noun)
        } else {
            format!(
                "{} · {}",
                count_label(songs, "track"),
                total_label(self.row_summary.duration)
            )
        };
        div()
            .w_full()
            .pt_3()
            .text_center()
            .text_xs()
            .text_color(cx.theme().muted_foreground.opacity(0.7))
            .child(text)
            .into_any_element()
    }

    fn render_headings(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let collections = self
            .view_kind()
            .is_some_and(|kind| kind.lists_collections());
        let mut headings = div()
            .h(px(32.))
            .flex_shrink_0()
            .px_3()
            .mb_1()
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(palette.hairline)
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(cx.theme().muted_foreground);
        let space = |width: f32| div().w(px(width)).flex_shrink_0();
        let mut heading = |label, key, right, width: f32| {
            self.column_heading(label, key, right, cx)
                .w(px(width))
                .flex_shrink_0()
        };
        headings = headings.when(self.selection.choosing, |d| d.child(space(16.)));
        if collections {
            let table = self.collection_columns(window);
            headings = headings.child(space(columns::ARTWORK)).child(
                heading("Name", Some(SortKey::Title), false, 0.)
                    .w_auto()
                    .flex_1()
                    .flex_shrink(1.),
            );
            for (label, key, right, width) in [
                ("Artist", SortKey::Artist, false, table.artist),
                ("Year", SortKey::Year, true, table.year),
                ("Albums", SortKey::Albums, true, table.albums),
                ("Tracks", SortKey::Tracks, true, table.tracks),
                ("Time", SortKey::Duration, true, table.time),
                ("Plays", SortKey::Plays, true, table.plays),
            ] {
                if width > 0. {
                    headings = headings.child(heading(label, Some(key), right, width));
                }
            }
            // Play button and arrow.
            return headings
                .child(space(24.))
                .child(space(14.))
                .into_any_element();
        }
        let table = self.table_columns(window);
        headings = headings
            .child(space(columns::NUMBER).text_center().child("#"))
            .when(self.row_artwork(), |d| d.child(space(columns::ARTWORK)))
            .child(
                heading("Title", Some(SortKey::Title), false, 0.)
                    .w_auto()
                    .flex_1()
                    .flex_shrink(1.),
            );
        for (column, width) in table.columns {
            headings = headings.child(heading(
                column.label(),
                Some(column.sort_key()),
                columns::aligns_right(column),
                width,
            ));
        }
        headings
            .child(heading(
                "Time",
                Some(SortKey::Duration),
                true,
                columns::TIME,
            ))
            .child(space(table.actions))
            .into_any_element()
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
