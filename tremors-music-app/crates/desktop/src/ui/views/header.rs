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
        self.rebuild();
        cx.notify();
    }

    pub(in crate::ui) fn render_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let toolbar = div()
            .h(px(54.))
            .flex_shrink_0()
            .px_8()
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                Button::new("back")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::ChevronLeft))
                    .accessibility_label("Back")
                    .tooltip("Back · Alt+Left")
                    .disabled(self.history.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.go_back(window, cx);
                    })),
            )
            .child(div().w(px(380.)).max_w(relative(0.55)).child(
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

        let songs: Vec<_> = self
            .rows
            .iter()
            .filter_map(|row| {
                if let Row::Song { song, .. } = row {
                    Some(song)
                } else {
                    None
                }
            })
            .collect();
        let count = songs.len();
        let total: f64 = songs.iter().map(|song| song.duration).sum();
        let detail = matches!(
            self.page,
            Page::Album(..) | Page::Artist(_) | Page::Playlist(_) | Page::SmartPlaylist(_)
        );
        let track_count = count_label(count, "track");
        let description = match &self.page {
            Page::Home => {
                let albums_count = self
                    .snapshot
                    .songs
                    .iter()
                    .map(|s| (&s.album, &s.album_artist))
                    .collect::<std::collections::HashSet<_>>()
                    .len();
                let lossless = self
                    .snapshot
                    .songs
                    .iter()
                    .filter(|s| s.is_lossless())
                    .count();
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
            Page::Lyrics => "Synchronized and static lyrics from local files".into(),
            Page::SmartPlaylist(id) => {
                let query_str =
                    tremors_core::smart::all_smart_playlists(&self.preferences.smart_playlists)
                        .into_iter()
                        .find(|sp| sp.id == *id)
                        .map(|sp| sp.query)
                        .unwrap_or_default();
                format!(
                    "{track_count} · {} · Query: {query_str}",
                    duration_label(total)
                )
            }
            Page::Album(..) => {
                let mut metadata = Vec::new();
                if let Some(song) = songs.first() {
                    if !song.genre.is_empty() {
                        metadata.push(song.genre.clone());
                    }
                    if let Some(year) = song.year {
                        metadata.push(year.to_string());
                    }
                    let fmt = song.format_badge();
                    if !fmt.is_empty() {
                        metadata.push(fmt);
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
                    Button::new("play-all")
                        .primary()
                        .small()
                        .label("Play")
                        .icon(Icon::new(IconName::Play).size_3())
                        .on_click(cx.listener(|this, _, _, cx| this.play_visible(false, cx))),
                )
                .child(
                    Button::new("shuffle-all")
                        .small()
                        .label("Shuffle")
                        .icon(Icon::new(IconName::Shuffle).size_3())
                        .on_click(cx.listener(|this, _, _, cx| this.play_visible(true, cx))),
                );
        }

        // Album-level audiophile actions: Batch edit album tags & Scan album ReplayGain.
        if matches!(self.page, Page::Album(..)) && count > 0 {
            let album_ids: Vec<i64> = songs.iter().map(|s| s.id).collect();
            let rg_ids = album_ids.clone();
            actions = actions
                .child(
                    Button::new("album-batch-edit")
                        .ghost()
                        .small()
                        .label("Edit album tags")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate(Page::BatchMetadata(album_ids.clone()), window, cx);
                        })),
                )
                .child(
                    Button::new("album-rg-scan")
                        .ghost()
                        .small()
                        .label("Scan ReplayGain")
                        .disabled(self.scanning || self.rg_progress.is_some())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.library.cancel.store(false, Ordering::Relaxed);
                            this.status = "Analyzing album ReplayGain (EBU R128)…".into();
                            this.send_library(LibraryCommand::ScanReplayGain {
                                song_ids: rg_ids.clone(),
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
            actions = actions.child(
                Button::new("delete-smart-playlist")
                    .ghost()
                    .small()
                    .danger()
                    .label("Delete mix")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.preferences
                            .smart_playlists
                            .retain(|sp| sp.id != remove_id);
                        this.persist_modes();
                        this.navigate(Page::Home, window, cx);
                    })),
            );
        }

        if matches!(
            self.page,
            Page::Library
                | Page::Favorites
                | Page::Artist(_)
                | Page::Genre(_)
                | Page::SmartPlaylist(_)
        ) && count > 0
            && !(matches!(self.page, Page::Artist(_)) && self.show_artist_albums)
        {
            let view = cx.entity().downgrade();
            actions = actions.child(div().flex_1()).child(
                Button::new("sort")
                    .ghost()
                    .small()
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
                                        this.persist_modes();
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
                                    this.persist_modes();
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
            actions = actions.child(
                Button::new("clear-queue")
                    .ghost()
                    .small()
                    .label("Clear queue")
                    .disabled(count == 0)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.queue.clear();
                        this.stop();
                        this.rebuild();
                        cx.notify();
                    })),
            );
        }

        if matches!(self.page, Page::Artist(_)) {
            actions = actions
                .when(self.show_artist_albums, |row| row.child(div().flex_1()))
                .child(
                    Button::new("artist-albums-tab")
                        .small()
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
                        .label("Songs")
                        .selected(!self.show_artist_albums)
                        .when(!self.show_artist_albums, |b| b.primary())
                        .when(self.show_artist_albums, |b| b.ghost())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_artist_albums = false;
                            this.page_revision += 1;
                            cx.notify();
                        })),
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
                            this.rebuild();
                            cx.notify();
                        }
                    })),
            );
        }

        if count > 0 && !(matches!(self.page, Page::Artist(_)) && self.show_artist_albums) {
            actions = actions.child(
                Button::new("select-tracks")
                    .small()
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

        let artwork_key = match &self.page {
            Page::Artist(name) => Some(format!("artist:{name}")),
            Page::Playlist(id) => Some(format!("playlist:{id}")),
            _ => None,
        };
        if let Some(key) = artwork_key.clone() {
            let reset_key = key.clone();
            actions = actions.child(
                Button::new("choose-collection-art")
                    .ghost()
                    .small()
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
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().primary)
                    .child(kind),
            );
        }
        heading = heading.child(
            div()
                .when(detail, |d| d.text_3xl())
                .when(!detail, |d| d.text_2xl())
                .line_clamp(2)
                .font_weight(FontWeight::BOLD)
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
                                .font_weight(FontWeight::MEDIUM)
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
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(description),
            )
            .when(
                count > 0
                    || matches!(
                        self.page,
                        Page::Playlists
                            | Page::Playlist(_)
                            | Page::SmartPlaylist(_)
                            | Page::Artist(_)
                            | Page::Queue
                            | Page::Folder(_)
                    ),
                |d| d.child(div().mt_3().child(actions)),
            );

        let cover = artwork_key
            .and_then(|key| self.snapshot.artwork.get(&key).cloned())
            .or_else(|| songs.iter().find_map(|song| song.cover.clone()));

        let hero = if detail {
            let mut card = div()
                .mx_8()
                .mt_5()
                .mb_4()
                .p_5()
                .rounded_xl()
                .bg(palette.card)
                .border_1()
                .border_color(cx.theme().border)
                .flex()
                .items_center()
                .gap_6();
            if !matches!(self.page, Page::SmartPlaylist(_)) || cover.is_some() {
                card = card.child(
                    div()
                        .w(px(if self.gallery_columns < 4 { 116. } else { 148. }))
                        .flex_shrink_0()
                        .child(collection_artwork(
                            cover,
                            matches!(self.page, Page::Artist(_)),
                            cx,
                        )),
                );
            }
            card.child(heading)
        } else {
            div()
                .px_8()
                .pt_5()
                .pb_4()
                .flex()
                .items_center()
                .gap_6()
                .child(heading)
        };

        div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(hero)
            .into_any_element()
    }
}
