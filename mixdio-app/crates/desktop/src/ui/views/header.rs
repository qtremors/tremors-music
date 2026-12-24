// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Streamlined studio top bar and editorial collection / page headers.

use super::*;

impl MusicApp {
    pub(in crate::ui) fn play_songs(
        &mut self,
        songs: Vec<Arc<Song>>,
        shuffle: bool,
        cx: &mut Context<Self>,
    ) {
        if songs.is_empty() {
            return;
        }
        self.queue.set_shuffle(false);
        self.queue.replace(songs, 0);
        self.queue.set_shuffle(shuffle);
        self.persist_modes();
        self.load_current();
        self.queue_changed();
        cx.notify();
    }

    pub(in crate::ui) fn render_header(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.studio_palette();
        let light = self.preferences.light_theme;

        let toolbar = div()
            .h(px(60.))
            .flex_shrink_0()
            .px_8()
            .flex()
            .items_center()
            .gap_3()
            .child(
                Button::new("back")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(Icon::new(IconName::ChevronLeft))
                    .accessibility_label("Back")
                    .tooltip("Back · Alt+Left")
                    .disabled(self.history.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.go_back(window, cx);
                    })),
            )
            .child(
                Button::new("forward")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(Icon::new(IconName::ChevronRight))
                    .accessibility_label("Forward")
                    .tooltip("Forward · Alt+Right")
                    .disabled(self.future.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.go_forward(window, cx);
                    })),
            )
            .child(div().w(px(420.)).max_w(relative(0.55)).child(
                inputs::search(&self.search).disabled(matches!(
                    self.page,
                    Page::Metadata(_) | Page::BatchMetadata(_) | Page::LyricsEditor(_)
                )),
            ))
            .child(div().flex_1())
            .when(!self.snapshot.roots.is_empty(), |d| {
                d.child(
                    Button::new("toolbar-rescan")
                        .ghost()
                        .small()
                        .rounded_full()
                        .icon(Icon::new(IconName::FolderSync).size_4())
                        .accessibility_label("Rescan music folders")
                        .tooltip("Rescan music folders")
                        .disabled(self.scanning)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_scan();
                            cx.notify();
                        })),
                )
            })
            .child(
                Button::new("toolbar-add-folder")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(Icon::new(IconName::FolderPlus).size_4())
                    .label("Add folder")
                    .accessibility_label("Add music folder")
                    .tooltip("Add music folder")
                    .disabled(self.picking_folder || self.scanning)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.pick_folder();
                        cx.notify();
                    })),
            );

        let artwork_key = actions::artwork_key(&self.page);

        let count = self.row_summary.count;
        let total = self.row_summary.duration;
        let first_song_meta = self.row_summary.first.clone();
        let first_song_cover = self.row_summary.cover.clone();

        let cover = artwork_key
            .as_ref()
            .and_then(|key| self.snapshot.artwork.get(key).cloned())
            .or(first_song_cover);

        let detail = matches!(
            self.page,
            Page::Album(..) | Page::Artist(_) | Page::Playlist(_) | Page::SmartPlaylist(_)
        );

        let ambient_tint = if detail {
            self.artwork_tint(cover.as_ref(), cx)
        } else if self.page == Page::Home {
            self.active_artwork_tint(cx)
        } else {
            None
        };

        let track_count = count_label(count, "track");
        let description = match &self.page {
            Page::Home => {
                let overview = &self.snapshot.overview;
                let (albums_count, lossless) = (overview.albums, overview.lossless);
                if !self.initialized {
                    String::new()
                } else if self.snapshot.songs.is_empty() {
                    "Offline studio library".to_owned()
                } else {
                    format!(
                        "{} · {} · {} lossless",
                        count_label(albums_count, "album"),
                        count_label(self.snapshot.songs.len(), "track"),
                        lossless
                    )
                }
            }
            Page::Search if self.query.trim().is_empty() => {
                "Filter by title, artist, album, or query syntax like format:flac rate>=96000."
                    .into()
            }
            Page::Search => format!(
                "{} matching \"{}\"",
                count_label(
                    self.rows
                        .iter()
                        .filter(|row| !matches!(row, Row::Heading(_)))
                        .count(),
                    "result"
                ),
                self.query.trim()
            ),
            Page::Albums => format!("{} in library", count_label(self.rows.len(), "album")),
            Page::Artists => format!("{} in library", count_label(self.rows.len(), "artist")),
            Page::Genres => format!("{} indexed", count_label(self.rows.len(), "genre")),
            Page::Playlists => format!(
                "{} curated locally",
                count_label(self.snapshot.playlists.len(), "playlist")
            ),
            Page::Favorites => format!("{track_count} · {}", total_label(total)),
            Page::Recent => format!("{track_count} · Recently imported"),
            Page::LyricsEditor(_) => "Plain, LRC, enhanced word-timed LRC, or TTML sidecar".into(),
            Page::Metadata(_) => "Native file tags & embedded artwork".into(),
            Page::BatchMetadata(ids) => count_label(ids.len(), "track"),
            Page::RecentlyPlayed => format!("{track_count} · Listening history"),
            Page::MostPlayed => format!("{track_count} · Most played"),
            Page::FolderBrowser => "Directory hierarchy across your indexed roots".into(),
            Page::Folder(path) => path.display().to_string(),
            Page::Folders => "Indexed music folders, exclusions, and scan diagnostics".into(),
            Page::Settings => "Audio output, 64-bit DSP, playback, and appearance".into(),
            Page::Listening => "What you play, kept only on this computer".into(),
            Page::CheckUp => {
                "Tags and files worth a look. Checking never changes your music.".into()
            }
            Page::Issue(issue) => format!("{track_count} · {}", issue.advice()),
            Page::Lyrics => "Synchronized and static lyrics from local files".into(),
            Page::SmartPlaylist(id) => {
                let about = match mixdio_core::smart::builtin_description(id) {
                    Some(description) => description.to_owned(),
                    None => self
                        .preferences
                        .smart_playlists
                        .iter()
                        .find(|mix| mix.id == *id)
                        .map(|mix| mix.query.clone())
                        .unwrap_or_default(),
                };
                format!("{track_count} · {} · {about}", total_label(total))
            }
            Page::Album(..) => {
                let mut metadata = Vec::new();
                if let Some((genre, year, fmt)) = &first_song_meta {
                    if !genre.is_empty() {
                        metadata.push(genre.clone());
                    }
                    if let Some(year) = year {
                        metadata.push(year.to_string());
                    }
                    if !fmt.is_empty() {
                        metadata.push(fmt.clone());
                    }
                }
                metadata.push(track_count);
                metadata.push(total_label(total));
                metadata.join(" · ")
            }
            Page::Artist(_) => format!(
                "{} · {track_count}",
                count_label(self.artist_collections.len(), "album")
            ),
            _ => format!("{track_count} · {}", total_label(total)),
        };

        let mut actions = div().flex().flex_wrap().items_center().gap_2();
        if !self.rows.is_empty() {
            actions = actions
                .child(
                    Button::new("play-all")
                        .primary()
                        .rounded_full()
                        .small()
                        .px_4()
                        .label("Play")
                        .icon(crate::ui::assets::Solid::Play.icon().size_3())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.play_songs(this.page_songs(), false, cx)
                        })),
                )
                .child(
                    Button::new("shuffle-all")
                        .small()
                        .rounded_full()
                        .icon(Icon::new(IconName::Shuffle).size_3())
                        .map(|button| {
                            // Beside the artwork of a narrow page there is only room for the icon.
                            if detail && self.page_width(window) < 800. {
                                button.accessibility_label("Shuffle").tooltip("Shuffle")
                            } else {
                                button.px_4().label("Shuffle")
                            }
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.play_songs(this.page_songs(), true, cx)
                        })),
                );
        }

        if self.page == Page::Search && count > 0 {
            actions = actions.child(
                Button::new("save-search")
                    .ghost()
                    .small()
                    .rounded_full()
                    .label("Save as smart mix")
                    .on_click(cx.listener(|this, _, window, cx| {
                        let query = this.query.trim().to_owned();
                        this.edit_smart_mix(None, query, window, cx);
                    })),
            );
        }

        if self.page == Page::Playlists {
            actions = actions
                .child(
                    Button::new("page-new-playlist")
                        .small()
                        .rounded_full()
                        .label("New playlist")
                        .icon(Icon::new(IconName::Plus).size_3())
                        .on_click(cx.listener(|this, _, window, cx| this.new_playlist(window, cx))),
                )
                .child(
                    Button::new("import-playlist")
                        .small()
                        .rounded_full()
                        .label("Import M3U")
                        .disabled(self.picking_file)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pick_file(file_tasks::FileTask::ImportPlaylist);
                            cx.notify();
                        })),
                );
        }

        if self.page == Page::Lyrics && self.queue.current().is_some() {
            actions = actions
                .child(self.lyric_tools_button(cx))
                .when(self.lyric_tools, |row| {
                    row.child(self.render_lyric_tools(cx))
                });
        }

        if self.page == Page::Queue {
            actions = actions.child(self.queue_menu("page-queue-menu", cx));
        }

        if matches!(self.page, Page::Artist(_)) {
            actions = actions.child(
                div()
                    .p(px(3.))
                    .rounded_full()
                    .bg(palette.pill)
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("artist-albums-tab")
                            .small()
                            .rounded_full()
                            .label("Albums")
                            .selected(self.show_artist_albums)
                            .when(self.show_artist_albums, |b| b.primary())
                            .when(!self.show_artist_albums, |b| b.ghost())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_artist_albums = true;
                                this.selection.clear();
                                this.page_revision += 1;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("artist-songs-tab")
                            .small()
                            .rounded_full()
                            .label("Songs")
                            .selected(!self.show_artist_albums)
                            .when(!self.show_artist_albums, |b| b.primary())
                            .when(self.show_artist_albums, |b| b.ghost())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_artist_albums = false;
                                this.selection.clear();
                                this.page_revision += 1;
                                cx.notify();
                            })),
                    ),
            );
        }

        if self.page == Page::Folders && !self.snapshot.roots.is_empty() {
            actions = actions.child(
                Button::new("browse-folders")
                    .small()
                    .rounded_full()
                    .label("Browse folders")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.navigate(Page::FolderBrowser, window, cx)
                    })),
            );
        }

        if self.view_kind().is_some() && !self.listed().is_empty() {
            let choosing = self.selection.choosing;
            actions = actions.child(
                Button::new("select-entries")
                    .small()
                    .rounded_full()
                    .label(if choosing { "Done" } else { "Select" })
                    .selected(choosing)
                    .when(choosing, |b| b.primary())
                    .when(!choosing, |b| b.ghost())
                    .tooltip("Ctrl or Shift and a click also select")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selection.clear();
                        this.selection.choosing = !choosing;
                        cx.notify();
                    })),
            );
        }

        // Everything else about what this page shows.
        if (count > 0 && !matches!(self.page, Page::Queue | Page::Search))
            || matches!(self.page, Page::Playlist(_) | Page::SmartPlaylist(_))
        {
            actions = actions.child(
                Button::new("page-menu")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(Icon::new(IconName::Ellipsis))
                    .accessibility_label("More actions")
                    .tooltip("More actions")
                    .dropdown_menu(self.collection_menu(&self.page, false, cx)),
            );
        }

        let mut heading = div().flex_1().min_w_0().flex().flex_col().gap_1();
        if detail {
            let kind = match self.page {
                Page::Album(..) => "ALBUM",
                Page::Artist(_) => "ARTIST",
                Page::SmartPlaylist(_) => "SMART MIX",
                _ => "PLAYLIST",
            };
            heading = heading.child(
                div()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(cx.theme().primary)
                    .child(kind),
            );
        }
        heading = heading.child(
            div()
                .when(detail, |d| d.text_3xl())
                .when(!detail, |d| d.text_2xl())
                .line_clamp(2)
                .font_weight(FontWeight::EXTRA_BOLD)
                .child(self.title()),
        );
        if let Page::Album(_, artist) = &self.page {
            let artist = artist.clone();
            let page = mixdio_core::model::split_multi_value(&artist)
                .into_iter()
                .next()
                .map_or_else(|| Page::Artist(artist.clone()), Page::Artist);
            heading = heading.child(
                div().flex().child(
                    Button::new("album-artist-link")
                        .ghost()
                        .px_0()
                        .small()
                        .accessibility_label(format!("Open artist {artist}"))
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cx.theme().primary)
                                .child(artist.clone()),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate(page.clone(), window, cx)
                        })),
                ),
            );
        }
        heading = heading
            .child(
                div()
                    .when(
                        matches!(
                            self.page,
                            Page::Album(..) | Page::Home | Page::SmartPlaylist(_)
                        ),
                        |d| d.font_family(cx.theme().mono_font_family.clone()),
                    )
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(description),
            )
            .when(self.has_page_actions(), |d| {
                d.child(div().mt_3().child(actions))
            });
        // Order and layout sit at the end of the heading, level with its last line.
        let options = self.render_view_options(cx);

        let hero = if detail {
            let mut hero_row = div().px_8().pt_4().pb_5().flex().items_end().gap_7();
            if !matches!(self.page, Page::SmartPlaylist(_)) || cover.is_some() {
                hero_row = hero_row.child(
                    div()
                        .w(px(if self.page_width(window) < 800. {
                            132.
                        } else {
                            172.
                        }))
                        .flex_shrink_0()
                        .child(collection_artwork(
                            cover,
                            172.,
                            matches!(self.page, Page::Artist(_)),
                            cx,
                        )),
                );
            }
            hero_row.child(heading).children(options)
        } else {
            div()
                .px_8()
                .pt_2()
                .pb_4()
                .flex()
                .items_end()
                .gap_6()
                .child(heading)
                .children(options)
        };

        let mut wrapper = div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(hero);

        if let Some(tint) = ambient_tint {
            let strength = if detail {
                if light { 0.18 } else { 0.30 }
            } else if light {
                0.10
            } else {
                0.15
            };
            wrapper = wrapper.bg(linear_gradient(
                180.,
                linear_color_stop(tint.opacity(strength), 0.0),
                linear_color_stop(cx.theme().background.opacity(0.0), 1.0),
            ));
        }

        wrapper.into_any_element()
    }

    fn has_page_actions(&self) -> bool {
        !self.rows.is_empty()
            || matches!(
                self.page,
                Page::Playlists
                    | Page::Playlist(_)
                    | Page::SmartPlaylist(_)
                    | Page::Artist(_)
                    | Page::Queue
                    | Page::Folder(_)
                    | Page::Lyrics
                    | Page::Folders
            )
    }
}
