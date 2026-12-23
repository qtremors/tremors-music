// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Streamlined studio top bar and editorial collection / page headers.

use super::*;

impl MusicApp {
    pub(in crate::ui) fn play_visible(&mut self, shuffle: bool, cx: &mut Context<Self>) {
        let songs = self.visible_songs();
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

    pub(in crate::ui) fn render_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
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

        let artwork_key = match &self.page {
            Page::Artist(name) => Some(format!("artist:{name}")),
            Page::Playlist(id) => Some(format!("playlist:{id}")),
            _ => None,
        };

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
                if self.snapshot.songs.is_empty() {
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
                count_label(self.rows.len(), "result"),
                self.query.trim()
            ),
            Page::Albums => format!("{} in library", count_label(self.rows.len(), "album")),
            Page::Artists => format!("{} in library", count_label(self.rows.len(), "artist")),
            Page::Genres => format!("{} indexed", count_label(self.rows.len(), "genre")),
            Page::Playlists => format!(
                "{} curated locally",
                count_label(self.snapshot.playlists.len(), "playlist")
            ),
            Page::Favorites => format!("{track_count} · {}", duration_label(total)),
            Page::Recent => format!("{track_count} · Recently imported"),
            Page::LyricsEditor(_) => "Plain, LRC, enhanced word-timed LRC, or TTML sidecar".into(),
            Page::Metadata(_) => "Native file tags & embedded artwork".into(),
            Page::BatchMetadata(ids) => {
                format!(
                    "Apply shared tags across {} selected tracks — blank fields stay untouched",
                    ids.len()
                )
            }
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
                let query_str =
                    mixdio_core::smart::all_smart_playlists(&self.preferences.smart_playlists)
                        .into_iter()
                        .find(|sp| sp.id == *id)
                        .map(|sp| sp.query)
                        .unwrap_or_default();
                format!("{track_count} · {} · {query_str}", duration_label(total))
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
                metadata.push(duration_label(total));
                metadata.join(" · ")
            }
            Page::Artist(_) => format!(
                "{} · {track_count}",
                count_label(self.artist_collections.len(), "album")
            ),
            _ => format!("{track_count} · {}", duration_label(total)),
        };

        let mut actions = div().flex().flex_wrap().items_center().gap_2();
        if count > 0 {
            actions = actions
                .child(
                    div()
                        .rounded_full()
                        .shadow(theme::StudioPalette::glow_shadow(cx.theme().primary))
                        .child(
                            Button::new("play-all")
                                .primary()
                                .rounded_full()
                                .small()
                                .px_4()
                                .label("Play")
                                .icon(Icon::new(IconName::Play).size_3())
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.play_visible(false, cx)),
                                ),
                        ),
                )
                .child(
                    Button::new("shuffle-all")
                        .small()
                        .rounded_full()
                        .px_4()
                        .label("Shuffle")
                        .icon(Icon::new(IconName::Shuffle).size_3())
                        .on_click(cx.listener(|this, _, _, cx| this.play_visible(true, cx))),
                );
        }

        // Album-level audiophile actions: Batch edit album tags & Scan album ReplayGain.
        if matches!(self.page, Page::Album(..)) && count > 0 {
            actions = actions
                .child(
                    Button::new("album-batch-edit")
                        .ghost()
                        .small()
                        .rounded_full()
                        .label("Edit album tags")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let ids = this.visible_songs().iter().map(|s| s.id).collect();
                            this.navigate(Page::BatchMetadata(ids), window, cx);
                        })),
                )
                .child(
                    Button::new("album-rg-scan")
                        .ghost()
                        .small()
                        .rounded_full()
                        .label("Scan ReplayGain")
                        .disabled(self.scanning || self.rg_progress.is_some())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.library.cancel.store(false, Ordering::Relaxed);
                            this.status = "Analyzing album ReplayGain (EBU R128)…".into();
                            this.send_library(LibraryCommand::ScanReplayGain {
                                song_ids: this.visible_songs().iter().map(|s| s.id).collect(),
                                album_mode: true,
                            });
                            cx.notify();
                        })),
                );
        }

        // Delete custom smart playlist action.
        if let Page::SmartPlaylist(id) = &self.page
            && !id.starts_with("builtin:")
        {
            let remove_id = id.clone();
            let edit_id = id.clone();
            actions = actions.child(
                Button::new("edit-smart-playlist")
                    .ghost()
                    .small()
                    .rounded_full()
                    .label("Edit mix")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.edit_smart_mix(Some(edit_id.clone()), String::new(), window, cx);
                    })),
            );
            actions = actions.child(
                Button::new("delete-smart-playlist")
                    .ghost()
                    .small()
                    .rounded_full()
                    .label("Delete mix")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.delete_smart_mix(&remove_id);
                        this.navigate(Page::Home, window, cx);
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

        // A mix that chooses its own order would ignore this menu.
        let ordered_mix = matches!(&self.page, Page::SmartPlaylist(id)
            if mixdio_core::smart::all_smart_playlists(&self.preferences.smart_playlists)
                .iter()
                .any(|mix| mix.id == *id
                    && mixdio_core::smart::Query::parse(&mix.query).is_ordered()));
        if matches!(
            self.page,
            Page::Library
                | Page::Favorites
                | Page::Artist(_)
                | Page::Genre(_)
                | Page::SmartPlaylist(_)
        ) && count > 0
            && !ordered_mix
            && !(matches!(self.page, Page::Artist(_)) && self.show_artist_albums)
        {
            let view = cx.entity().downgrade();
            actions = actions.child(div().flex_1()).child(
                Button::new("sort")
                    .ghost()
                    .small()
                    .rounded_full()
                    .label(format!(
                        "{} {}",
                        self.preferences.sort.label(),
                        if self.preferences.descending {
                            "↓"
                        } else {
                            "↑"
                        }
                    ))
                    .dropdown_menu(move |mut menu, _, _| {
                        for sort in SongSort::ALL {
                            let view = view.clone();
                            menu = menu.item(PopupMenuItem::new(sort.label()).on_click(
                                move |_, _, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        this.preferences.sort = sort;
                                        this.save_preferences_soon();
                                        this.rebuild();
                                        cx.notify();
                                    });
                                },
                            ));
                        }
                        let view = view.clone();
                        menu.item(
                            PopupMenuItem::new("Reverse order").on_click(move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.preferences.descending = !this.preferences.descending;
                                    this.save_preferences_soon();
                                    this.rebuild();
                                    cx.notify();
                                });
                            }),
                        )
                    }),
            );
        }

        if self.page == Page::Albums && !self.rows.is_empty() {
            let view = cx.entity().downgrade();
            actions = actions.child(div().flex_1()).child(
                Button::new("album-sort")
                    .ghost()
                    .small()
                    .rounded_full()
                    .label(format!(
                        "{} {}",
                        self.preferences.album_sort.label(),
                        if self.preferences.albums_descending {
                            "↓"
                        } else {
                            "↑"
                        }
                    ))
                    .accessibility_label("Sort albums")
                    .dropdown_menu(move |mut menu, _, _| {
                        for sort in AlbumSort::ALL {
                            let view = view.clone();
                            menu = menu.item(PopupMenuItem::new(sort.label()).on_click(
                                move |_, _, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        // Newest first is what a date sort is usually for.
                                        if this.preferences.album_sort != sort {
                                            this.preferences.albums_descending =
                                                matches!(sort, AlbumSort::Year | AlbumSort::Added);
                                        }
                                        this.preferences.album_sort = sort;
                                        this.save_preferences_soon();
                                        this.rebuild();
                                        cx.notify();
                                    });
                                },
                            ));
                        }
                        let view = view.clone();
                        menu.item(
                            PopupMenuItem::new("Reverse order").on_click(move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.preferences.albums_descending =
                                        !this.preferences.albums_descending;
                                    this.save_preferences_soon();
                                    this.rebuild();
                                    cx.notify();
                                });
                            }),
                        )
                    }),
            );
        }

        if self.page == Page::Playlists {
            actions = actions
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
                )
                .child(
                    Button::new("page-new-playlist")
                        .primary()
                        .small()
                        .rounded_full()
                        .label("New playlist")
                        .icon(Icon::new(IconName::Plus).size_3())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.playlist_name.update(cx, |input, cx| {
                                input.set_value("", window, cx);
                            });
                            this.open_overlay(Overlay::CreatePlaylist, window, cx);
                            cx.notify();
                        })),
                );
        }

        if self.page == Page::Queue {
            actions = actions.child(self.queue_menu("page-queue-menu", cx));
        }

        if matches!(self.page, Page::Artist(_)) {
            actions = actions
                .when(self.show_artist_albums, |row| row.child(div().flex_1()))
                .child(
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
                                    this.selection_mode = false;
                                    this.selected_songs.clear();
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
                                    this.page_revision += 1;
                                    cx.notify();
                                })),
                        ),
                );
        }

        if let Page::Playlist(id) = self.page {
            let view = cx.entity().downgrade();
            actions = actions
                .child(div().flex_1())
                .child(
                    Button::new("export-playlist")
                        .ghost()
                        .small()
                        .rounded_full()
                        .label("Export M3U")
                        .disabled(self.picking_file)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.pick_file(file_tasks::FileTask::ExportPlaylist(id, true));
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("playlist-options")
                        .ghost()
                        .small()
                        .rounded_full()
                        .icon(Icon::new(IconName::Ellipsis))
                        .accessibility_label("Playlist options")
                        .tooltip("Playlist options")
                        .dropdown_menu(move |menu, _, _| {
                            let rename_view = view.clone();
                            let delete_view = view.clone();
                            menu.item(PopupMenuItem::new("Rename playlist").on_click(
                                move |_, window, cx| {
                                    let _ = rename_view.update(cx, |this, cx| {
                                        let name = this
                                            .snapshot
                                            .playlists
                                            .iter()
                                            .find(|p| p.id == id)
                                            .map(|p| p.name.clone())
                                            .unwrap_or_default();
                                        this.playlist_name.update(cx, |input, cx| {
                                            input.set_value(name, window, cx);
                                        });
                                        this.open_overlay(Overlay::RenamePlaylist(id), window, cx);
                                        cx.notify();
                                    });
                                },
                            ))
                            .item(
                                PopupMenuItem::new("Delete playlist").on_click(
                                    move |_, window, cx| {
                                        let _ = delete_view.update(cx, |this, cx| {
                                            this.open_overlay(
                                                Overlay::DeletePlaylist(id),
                                                window,
                                                cx,
                                            );
                                            cx.notify();
                                        });
                                    },
                                ),
                            )
                        }),
                );
        }

        if let Page::Folder(folder) = self.page.clone() {
            actions = actions.child(
                Button::new("play-folder-tree")
                    .small()
                    .rounded_full()
                    .label("Play folder & subfolders")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let songs: Vec<_> = this
                            .snapshot
                            .songs
                            .iter()
                            .filter(|s| s.path.starts_with(&folder))
                            .cloned()
                            .collect();
                        if !songs.is_empty() {
                            this.queue.replace(songs, 0);
                            this.load_current();
                            this.queue_changed();
                            cx.notify();
                        }
                    })),
            );
        }

        if count > 0 && !(matches!(self.page, Page::Artist(_)) && self.show_artist_albums) {
            actions = actions.child(
                Button::new("select-tracks")
                    .small()
                    .rounded_full()
                    .label(if self.selection_mode {
                        "Done"
                    } else {
                        "Select"
                    })
                    .selected(self.selection_mode)
                    .when(self.selection_mode, |b| b.primary())
                    .when(!self.selection_mode, |b| b.ghost())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.selection_mode = !this.selection_mode;
                        this.selected_songs.clear();
                        cx.notify();
                    })),
            );
        }

        if let Some(key) = artwork_key.clone() {
            let reset_key = key.clone();
            actions = actions.child(
                Button::new("choose-collection-art")
                    .ghost()
                    .small()
                    .rounded_full()
                    .label("Artwork")
                    .disabled(self.picking_file)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.pick_file(file_tasks::FileTask::Artwork(key.clone()));
                        cx.notify();
                    })),
            );
            if self.snapshot.artwork.contains_key(&reset_key) {
                actions = actions.child(
                    Button::new("reset-collection-art")
                        .ghost()
                        .small()
                        .rounded_full()
                        .label("Reset art")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.send_library(LibraryCommand::SetArtwork(reset_key.clone(), None));
                            cx.notify();
                        })),
                );
            }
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
                            this.navigate(Page::Artist(artist.clone()), window, cx)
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
            .when(
                count > 0
                    || matches!(
                        self.page,
                        Page::Albums
                            | Page::Playlists
                            | Page::Playlist(_)
                            | Page::SmartPlaylist(_)
                            | Page::Artist(_)
                            | Page::Queue
                            | Page::Folder(_)
                    ),
                |d| d.child(div().mt_3().child(actions)),
            );

        let hero = if detail {
            let mut hero_row = div().px_8().pt_4().pb_6().flex().items_end().gap_7();
            if !matches!(self.page, Page::SmartPlaylist(_)) || cover.is_some() {
                hero_row = hero_row.child(
                    div()
                        .w(px(if self.gallery_columns < 4 { 132. } else { 172. }))
                        .flex_shrink_0()
                        .child(collection_artwork(
                            cover,
                            172.,
                            matches!(self.page, Page::Artist(_)),
                            cx,
                        )),
                );
            }
            hero_row.child(heading)
        } else {
            div()
                .px_8()
                .pt_2()
                .pb_5()
                .flex()
                .items_center()
                .gap_6()
                .child(heading)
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
}
