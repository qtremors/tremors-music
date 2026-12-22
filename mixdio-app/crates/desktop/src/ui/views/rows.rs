// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Song rows, group cards, context actions, and drag-and-drop.

use super::*;

impl MusicApp {
    fn play_row(
        &mut self,
        index: usize,
        queue_index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        if let Some(qindex) = queue_index {
            self.queue.select(qindex);
        } else {
            let Some(selected) = song_index(&self.rows, index) else {
                return;
            };
            self.queue.replace(self.visible_songs(), selected);
        }
        self.load_current();
        self.rebuild();
        cx.notify();
    }

    pub(in crate::ui) fn render_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(row) = self.rows.get(index).cloned() else {
            return div().into_any_element();
        };
        match row {
            Row::Group {
                title,
                subtitle,
                cover,
                page,
            } => {
                let focus = self.collection_focus(
                    &format!("table-{}-{index}", self.page_revision),
                    super::super::scrolling::FocusTarget::Table(index),
                    window,
                    cx,
                );
                let activated = page.clone();
                let palette = self.studio_palette();
                div()
                    .id(("group", index))
                    .track_focus(&focus)
                    .tab_stop(true)
                    .key_context("CollectionCard")
                    .role(gpui_kit::accesskit::Role::Button)
                    .aria_label(format!("Open {title}"))
                    .focus_visible(|d| {
                        d.bg(palette.card)
                            .border_1()
                            .border_color(cx.theme().primary)
                    })
                    .on_action(
                        cx.listener(move |this, _: &ActivateCollection, window, cx| {
                            this.navigate(activated.clone(), window, cx)
                        }),
                    )
                    .w_full()
                    .h(px(54.))
                    .px_4()
                    .rounded_xl()
                    .flex()
                    .items_center()
                    .gap_4()
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.card))
                    .child(cover_element(cover, 38., cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().font_weight(FontWeight::BOLD).child(title))
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(subtitle),
                            ),
                    )
                    .child(
                        Icon::new(IconName::ChevronRight).text_color(cx.theme().muted_foreground),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigate(page.clone(), window, cx)
                    }))
                    .into_any_element()
            }
            Row::Song {
                song,
                entry,
                queue_index,
            } => {
                let menu_song = song.clone();
                let id = song.id;
                let playing = if let Some(qindex) = queue_index {
                    self.queue.current_index() == Some(qindex)
                } else {
                    self.queue.current().is_some_and(|s| s.id == id)
                };
                let palette = self.studio_palette();
                let table = self.table_columns(window);
                let subtitle = match &self.page {
                    Page::Album(_, album_artist) => (!song.artist.is_empty()
                        && song.artist != *album_artist)
                        .then(|| song.artist.clone()),
                    _ => table
                        .details
                        .is_none()
                        .then(|| format!("{} · {}", song.artist, song.album)),
                };
                let mut row = div()
                    .id(("track", index))
                    .w_full()
                    .h(px(52.))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded_xl()
                    .hover(|s| s.bg(palette.card))
                    .when(playing, |s| {
                        s.bg(cx.theme().primary.opacity(if self.preferences.light_theme {
                            0.12
                        } else {
                            0.16
                        }))
                    });
                row = row
                    .when(self.selection_mode, |row| {
                        row.child(
                            Checkbox::new(("select-song", index))
                                .accessibility_label(format!("Select {}", song.title))
                                .checked(self.selected_songs.contains(&id))
                                .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                    if *checked {
                                        this.selected_songs.insert(id);
                                    } else {
                                        this.selected_songs.remove(&id);
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        Button::new(("play-track", index))
                            .ghost()
                            .small()
                            .rounded_full()
                            .w(px(columns::NUMBER))
                            .flex_shrink_0()
                            .px_0()
                            .accessibility_label(format!("Play {}", song.title))
                            .when(playing, |b| {
                                b.icon(
                                    Icon::new(IconName::Volume2)
                                        .size_4()
                                        .text_color(cx.theme().primary),
                                )
                            })
                            .when(!playing, |b| {
                                let number = if matches!(self.page, Page::Album(..)) {
                                    song.track.unwrap_or(index as u32 + 1)
                                } else if self.page == Page::Search {
                                    song_index(&self.rows, index).unwrap_or(index) as u32 + 1
                                } else {
                                    index as u32 + 1
                                };
                                b.child(
                                    div()
                                        .w_full()
                                        .text_center()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(number.to_string()),
                                )
                            })
                            .tooltip("Play this track")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.play_row(index, queue_index, window, cx);
                            })),
                    )
                    .when(self.preferences.show_artwork, |row| {
                        row.child(cover_element(song.cover.clone(), 38., cx))
                    })
                    .child(
                        div()
                            .id(("track-title", index))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                if event.click_count() == 2 {
                                    this.play_row(index, queue_index, window, cx);
                                }
                            }))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(if playing {
                                        FontWeight::BOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .when(playing, |d| d.text_color(cx.theme().primary))
                                    .child(song.title.clone()),
                            )
                            .when_some(subtitle, |d, subtitle| {
                                d.child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(subtitle),
                                )
                            }),
                    )
                    .when_some(table.details, |row, (artist_width, album_width)| {
                        let artist = song.artist.clone();
                        let artist_kb = artist.clone();
                        let album = song.album.clone();
                        let album_kb = album.clone();
                        let album_artist = song.album_artist.clone();
                        let album_artist_kb = album_artist.clone();
                        let artist_focus = self.collection_focus(
                            &format!("track-artist-{}-{index}", self.page_revision),
                            super::super::scrolling::FocusTarget::Table(index),
                            window,
                            cx,
                        );
                        let album_focus = self.collection_focus(
                            &format!("track-album-{}-{index}", self.page_revision),
                            super::super::scrolling::FocusTarget::Table(index),
                            window,
                            cx,
                        );
                        row.child(
                            div()
                                .id(("track-artist", index))
                                .track_focus(&artist_focus)
                                .tab_index(0)
                                .key_context("CollectionCard")
                                .role(gpui_kit::accesskit::Role::Link)
                                .aria_label(format!("Artist {}", song.artist))
                                .focus(|d| d.text_color(cx.theme().primary))
                                .w(px(artist_width))
                                .flex_shrink_0()
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .hover(|d| d.text_color(cx.theme().foreground))
                                .cursor_pointer()
                                .child(song.artist.clone())
                                .on_action(cx.listener(
                                    move |this, _: &ActivateCollection, window, cx| {
                                        this.navigate(Page::Artist(artist_kb.clone()), window, cx)
                                    },
                                ))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.navigate(Page::Artist(artist.clone()), window, cx)
                                })),
                        )
                        .child(
                            div()
                                .id(("track-album", index))
                                .track_focus(&album_focus)
                                .tab_index(0)
                                .key_context("CollectionCard")
                                .role(gpui_kit::accesskit::Role::Link)
                                .aria_label(format!("Album {}", song.album))
                                .focus(|d| d.text_color(cx.theme().primary))
                                .w(px(album_width))
                                .flex_shrink_0()
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .hover(|d| d.text_color(cx.theme().foreground))
                                .cursor_pointer()
                                .child(song.album.clone())
                                .on_action(cx.listener(
                                    move |this, _: &ActivateCollection, window, cx| {
                                        this.navigate(
                                            Page::Album(album_kb.clone(), album_artist_kb.clone()),
                                            window,
                                            cx,
                                        )
                                    },
                                ))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.navigate(
                                        Page::Album(album.clone(), album_artist.clone()),
                                        window,
                                        cx,
                                    )
                                })),
                        )
                    })
                    .when(table.format, |row| {
                        let badge = song.format_badge();
                        let hires = song.is_hires();
                        row.child(
                            div()
                                .w(px(columns::FORMAT))
                                .flex_shrink_0()
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .px_2()
                                        .py(px(2.))
                                        .rounded_full()
                                        .bg(if hires { palette.gold_bg } else { palette.pill })
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if hires {
                                            palette.gold
                                        } else {
                                            cx.theme().muted_foreground
                                        })
                                        .truncate()
                                        .child(badge),
                                ),
                        )
                    })
                    .child(
                        div()
                            .w(px(columns::TIME))
                            .flex_shrink_0()
                            .text_right()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(duration_label(song.duration)),
                    );
                let mut actions =
                    div()
                        .w(px(table.actions))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            Button::new(("favorite", index))
                                .ghost()
                                .small()
                                .rounded_full()
                                .icon(Icon::new(IconName::Heart).when(song.favorite, |icon| {
                                    icon.text_color(cx.theme().primary)
                                }))
                                .accessibility_label(if song.favorite {
                                    format!("Remove {} from favorites", song.title)
                                } else {
                                    format!("Add {} to favorites", song.title)
                                })
                                .selected(song.favorite)
                                .toggled(song.favorite)
                                .tooltip(if song.favorite {
                                    "Remove favorite"
                                } else {
                                    "Favorite"
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send_library(LibraryCommand::Favorite(id));
                                    cx.notify();
                                })),
                        );
                if let (Page::Playlist(playlist), Some(entry)) = (self.page.clone(), entry) {
                    if table.reorder {
                        actions = actions
                            .child(
                                Button::new(("up", index))
                                    .ghost()
                                    .small()
                                    .icon(Icon::new(IconName::ChevronUp))
                                    .accessibility_label("Move track up")
                                    .tooltip("Move up")
                                    .disabled(index == 0)
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        this.send_library(LibraryCommand::MoveEntry(
                                            playlist, entry, -1,
                                        ))
                                    })),
                            )
                            .child(
                                Button::new(("down", index))
                                    .ghost()
                                    .small()
                                    .icon(Icon::new(IconName::ChevronDown))
                                    .accessibility_label("Move track down")
                                    .tooltip("Move down")
                                    .disabled(index + 1 >= self.rows.len())
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        this.send_library(LibraryCommand::MoveEntry(
                                            playlist, entry, 1,
                                        ))
                                    })),
                            );
                    }
                    actions = actions.child(
                        Button::new(("remove", index))
                            .ghost()
                            .small()
                            .icon(Icon::new(IconName::X))
                            .accessibility_label("Remove from playlist")
                            .tooltip("Remove this playlist entry")
                            .on_click(cx.listener(move |this, _, _, _| {
                                this.send_library(LibraryCommand::RemoveEntry(entry))
                            })),
                    );
                }
                if table.reorder
                    && let Some(qindex) = queue_index
                {
                    for (label, delta, icon) in [
                        ("queue-up", -1, IconName::ChevronUp),
                        ("queue-down", 1, IconName::ChevronDown),
                    ] {
                        let action_label = if delta < 0 { "Move up" } else { "Move down" };
                        actions = actions.child(
                            Button::new((label, index))
                                .ghost()
                                .small()
                                .icon(Icon::new(icon))
                                .accessibility_label(action_label)
                                .tooltip(action_label)
                                .disabled(
                                    (delta < 0 && qindex == 0)
                                        || (delta > 0 && qindex + 1 >= self.queue.len()),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.queue
                                        .move_to(qindex, qindex.saturating_add_signed(delta));
                                    this.persist_queue();
                                    this.rebuild();
                                    cx.notify();
                                })),
                        );
                    }
                }
                if let Some(qindex) = queue_index {
                    actions = actions.child(
                        Button::new(("queue-remove", index))
                            .ghost()
                            .small()
                            .rounded_full()
                            .icon(Icon::new(IconName::X))
                            .accessibility_label("Remove from queue")
                            .tooltip("Remove from queue")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let was_playing = this.is_playing || this.loading;
                                let current_removed = this.queue.remove(qindex);
                                if current_removed {
                                    if this.queue.is_empty() || !was_playing {
                                        this.stop();
                                    } else {
                                        this.load_current();
                                    }
                                }
                                this.persist_queue();
                                this.rebuild();
                                cx.notify();
                            })),
                    );
                }
                let playlist = if let (Page::Playlist(pl), Some(entry)) = (&self.page, entry) {
                    Some((*pl, entry))
                } else {
                    None
                };
                if queue_index.is_some() || playlist.is_some() {
                    let drag = RowDrag {
                        queue_index,
                        playlist,
                        title: menu_song.title.clone(),
                    };
                    row = row
                        .on_drag(drag, |info: &RowDrag, _, _, cx| cx.new(|_| info.clone()))
                        .on_drop(cx.listener(move |this, drag: &RowDrag, _, cx| {
                            if let (Some(from), Some(to)) = (drag.queue_index, queue_index) {
                                if from != to {
                                    this.queue.move_to(from, to);
                                    this.persist_queue();
                                    this.rebuild();
                                }
                            } else if let (Some((pl, entry)), Some((target_pl, target_entry))) =
                                (drag.playlist, playlist)
                                && pl == target_pl
                                && entry != target_entry
                                && let Some(playlist) =
                                    this.snapshot.playlists.iter().find(|p| p.id == pl)
                            {
                                let from = playlist.entries.iter().position(|e| e.id == entry);
                                let to = playlist.entries.iter().position(|e| e.id == target_entry);
                                if let (Some(from), Some(to)) = (from, to)
                                    && from != to
                                {
                                    this.send_library(LibraryCommand::MoveEntry(
                                        pl,
                                        entry,
                                        to as isize - from as isize,
                                    ));
                                }
                            }
                            cx.notify();
                        }));
                }
                let view = cx.entity().downgrade();
                let build_menu =
                    move |mut menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                        for label in [
                            "Play next",
                            "Add to queue",
                            "Favorite / unfavorite",
                            "Add to playlist",
                            "Go to album",
                            "Go to artist",
                            "Move up",
                            "Move down",
                            "Edit metadata",
                            "Scan ReplayGain",
                            "Track details",
                        ] {
                            if matches!(label, "Move up" | "Move down")
                                && queue_index.is_none()
                                && playlist.is_none()
                            {
                                continue;
                            }
                            let view = view.clone();
                            let song = menu_song.clone();
                            menu = menu.item(PopupMenuItem::new(label).on_click(
                                move |_, window, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        match label {
                                            "Edit metadata" => {
                                                if song.is_cue_track() {
                                                    this.status = "CUE tracks are defined by their .cue sheet and cannot be edited individually.".into();
                                                } else {
                                                    this.open_metadata(song.id, window, cx)
                                                }
                                            }
                                            "Scan ReplayGain" => {
                                                this.library.cancel.store(false, Ordering::Relaxed);
                                                this.status = format!("Scanning ReplayGain for {}…", song.title);
                                                this.send_library(LibraryCommand::ScanReplayGain {
                                                    song_ids: vec![song.id],
                                                    album_mode: false,
                                                });
                                            }
                                            "Play next" => {
                                                this.queue.play_next((*song).clone());
                                                this.persist_queue();
                                                this.status = "Added to play next.".into();
                                                this.rebuild();
                                            }
                                            "Add to queue" => {
                                                this.queue.append((*song).clone());
                                                this.persist_queue();
                                                this.rebuild();
                                            }
                                            "Favorite / unfavorite" => {
                                                this.send_library(LibraryCommand::Favorite(song.id))
                                            }
                                            "Add to playlist" => this.open_overlay(
                                                Overlay::AddToPlaylist(song.id),
                                                window,
                                                cx,
                                            ),
                                            "Go to album" => this.navigate(
                                                Page::Album(
                                                    song.album.clone(),
                                                    song.album_artist.clone(),
                                                ),
                                                window,
                                                cx,
                                            ),
                                            "Go to artist" => this.navigate(
                                                Page::Artist(song.artist.clone()),
                                                window,
                                                cx,
                                            ),
                                            "Move up" | "Move down" => {
                                                let delta = if label == "Move up" { -1 } else { 1 };
                                                if let Some(from) = queue_index {
                                                    if let Some(to) =
                                                        from.checked_add_signed(delta)
                                                    {
                                                        this.queue.move_to(from, to);
                                                        this.persist_queue();
                                                        this.rebuild();
                                                    }
                                                } else if let Some((playlist, entry)) = playlist {
                                                    this.send_library(LibraryCommand::MoveEntry(
                                                        playlist, entry, delta,
                                                    ));
                                                }
                                            }
                                            _ => this.open_overlay(
                                                Overlay::Details(Box::new((*song).clone())),
                                                window,
                                                cx,
                                            ),
                                        }
                                        cx.notify();
                                    });
                                },
                            ));
                        }
                        menu
                    };
                row.child(
                    actions.child(
                        Button::new(("track-menu", index))
                            .ghost()
                            .small()
                            .icon(Icon::new(IconName::Ellipsis))
                            .accessibility_label(format!("Track actions for {}", song.title))
                            .tooltip("Track actions")
                            .dropdown_menu(build_menu.clone()),
                    ),
                )
                .context_menu(build_menu)
                .into_any_element()
            }
        }
    }

    pub(in crate::ui) fn render_card(
        &self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(row) = self.rows.get(index).cloned() else {
            return div().flex_1().into_any_element();
        };
        self.render_collection_card(
            row,
            format!("card-{index}"),
            scrolling::FocusTarget::Gallery(index),
            window,
            cx,
        )
    }

    pub(in crate::ui) fn render_collection_card(
        &self,
        row: Row,
        key: String,
        target: scrolling::FocusTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Row::Group {
            title,
            subtitle,
            cover,
            page,
        } = row
        else {
            return div().into_any_element();
        };
        let artist = matches!(page, Page::Artist(_));
        let tile = (f32::from(window.viewport_size().width)
            - columns::SIDEBAR_WIDTH
            - self.drawer_width())
            / self.gallery_columns as f32
            - 40.;
        let artwork = if let Page::Playlist(id) = page {
            let covers: Vec<_> = self
                .snapshot
                .playlists
                .iter()
                .find(|pl| pl.id == id)
                .into_iter()
                .flat_map(|pl| &pl.entries)
                .filter_map(|entry| self.snapshot.songs.iter().find(|s| s.id == entry.song_id))
                .take(4)
                .map(|s| s.cover.clone())
                .collect();
            if covers.len() > 1
                && !self
                    .snapshot
                    .artwork
                    .contains_key(&format!("playlist:{id}"))
            {
                let mut collage = div()
                    .w_full()
                    .aspect_ratio(1.)
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded_lg();
                for row in 0..2 {
                    collage = collage.child(div().flex().flex_1().min_h_0().children((0..2).map(
                        |col| {
                            let quadrant = row * 2 + col;
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(collage_tile(
                                    covers.get(quadrant).cloned().flatten(),
                                    tile / 2.,
                                    quadrant,
                                    cx,
                                ))
                        },
                    )));
                }
                collage.into_any_element()
            } else {
                collection_artwork(cover, tile, false, cx)
            }
        } else {
            collection_artwork(cover, tile, artist, cx)
        };
        let focus = self.collection_focus(&key, target, window, cx);
        let keyboard_page = page.clone();
        let label = format!("{title}, {subtitle}");
        let palette = self.studio_palette();
        div()
            .id(SharedString::from(key))
            .track_focus(&focus)
            .tab_index(0)
            .key_context("CollectionCard")
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(label)
            .border_1()
            .border_color(rgba(0x00000000))
            .focus(|d| d.border_color(cx.theme().primary))
            .on_action(
                cx.listener(move |this, _: &ActivateCollection, window, cx| {
                    this.navigate(keyboard_page.clone(), window, cx)
                }),
            )
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .rounded_2xl()
            .cursor_pointer()
            .hover(|d| d.bg(palette.card))
            .active(|d| d.bg(palette.card_high))
            .child(artwork)
            .child(
                div()
                    .mt_2()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .when(artist, |d| d.text_center())
                    .child(title),
            )
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .when(artist, |d| d.text_center())
                    .child(subtitle),
            )
            .on_click(
                cx.listener(move |this, _, window, cx| this.navigate(page.clone(), window, cx)),
            )
            .into_any_element()
    }
}
