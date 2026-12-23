// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Song rows, group cards, context actions, and drag-and-drop.

use super::*;
use mixdio_core::checkup::Issue;

#[derive(Clone, Copy)]
enum TrackAction {
    PlayNext,
    Enqueue,
    Radio,
    Favorite,
    AddToPlaylist,
    Move(isize),
    Remove,
    Album,
    Artist,
    Reveal,
    Edit,
    ReplayGain,
    Details,
}

/// Small artwork at the start of a row, round for artists.
fn row_artwork(cover: Option<PathBuf>, size: f32, round: bool, cx: &App) -> AnyElement {
    match cover {
        Some(path) if round => covers::cover_image(path, size)
            .size(px(size))
            .rounded_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        cover => cover_element(cover, size, cx),
    }
}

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
            let Some(selected) = song_index(self.listed(), index) else {
                return;
            };
            self.queue.replace(self.visible_songs(), selected);
        }
        self.load_current();
        self.queue_changed();
        cx.notify();
    }

    /// Actions for one track, for its menu button and for right-clicking.
    fn track_menu(
        song: Arc<Song>,
        queue_index: Option<usize>,
        playlist: Option<(i64, i64)>,
        movable: bool,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + Clone + 'static + use<>
    {
        let view = cx.entity().downgrade();
        move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            let mut groups = vec![
                vec![
                    ("Play next", TrackAction::PlayNext),
                    ("Add to queue", TrackAction::Enqueue),
                    ("Start radio", TrackAction::Radio),
                ],
                vec![
                    (
                        if song.favorite {
                            "Remove favorite"
                        } else {
                            "Favorite"
                        },
                        TrackAction::Favorite,
                    ),
                    ("Add to playlist…", TrackAction::AddToPlaylist),
                ],
                vec![
                    ("Go to album", TrackAction::Album),
                    ("Go to artist", TrackAction::Artist),
                    ("Show in folder", TrackAction::Reveal),
                ],
                vec![
                    ("Edit metadata", TrackAction::Edit),
                    ("Scan ReplayGain", TrackAction::ReplayGain),
                    ("Track details", TrackAction::Details),
                ],
            ];
            let mut place = Vec::new();
            if movable && (queue_index.is_some() || playlist.is_some()) {
                place.push(("Move up", TrackAction::Move(-1)));
                place.push(("Move down", TrackAction::Move(1)));
            }
            if playlist.is_some() {
                place.push(("Remove from playlist", TrackAction::Remove));
            } else if queue_index.is_some() {
                place.push(("Remove from queue", TrackAction::Remove));
            }
            if !place.is_empty() {
                groups.insert(2, place);
            }
            let mut menu = menu.scrollable(true).max_h(px(480.));
            for (index, group) in groups.into_iter().enumerate() {
                if index > 0 {
                    menu = menu.separator();
                }
                for (label, action) in group {
                    let view = view.clone();
                    let song = Arc::clone(&song);
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.track_action(action, &song, queue_index, playlist, window, cx);
                        });
                    }));
                }
            }
            menu
        }
    }

    fn track_action(
        &mut self,
        action: TrackAction,
        song: &Arc<Song>,
        queue_index: Option<usize>,
        playlist: Option<(i64, i64)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            TrackAction::PlayNext => {
                self.queue.play_next(Arc::clone(song));
                self.persist_queue();
                self.status = "Added to play next.".into();
                self.queue_changed();
            }
            TrackAction::Enqueue => {
                self.queue.append(Arc::clone(song));
                self.persist_queue();
                self.status = "Added to the queue.".into();
                self.queue_changed();
            }
            TrackAction::Radio => self.start_radio(Arc::clone(song)),
            TrackAction::Favorite => self.send_library(LibraryCommand::Favorite(song.id)),
            TrackAction::AddToPlaylist => {
                self.open_overlay(Overlay::AddToPlaylist(song.id), window, cx)
            }
            TrackAction::Move(by) => self.move_row(queue_index, playlist, by, cx),
            TrackAction::Remove => {
                if let Some((playlist, entry)) = playlist {
                    self.remove_playlist_entry(playlist, entry);
                } else if let Some(position) = queue_index {
                    self.remove_from_queue(position);
                }
            }
            TrackAction::Album => self.navigate(
                Page::Album(song.album.clone(), song.album_artist.clone()),
                window,
                cx,
            ),
            TrackAction::Artist => self.navigate(Page::Artist(song.artist.clone()), window, cx),
            TrackAction::Reveal => cx.reveal_path(song.audio_path()),
            TrackAction::Edit if song.is_cue_track() => {
                self.status =
                    "CUE tracks are defined by their .cue sheet and cannot be edited individually."
                        .into();
            }
            TrackAction::Edit => self.open_metadata(song.id, window, cx),
            TrackAction::ReplayGain => {
                self.library.cancel.store(false, Ordering::Relaxed);
                self.status = format!("Scanning ReplayGain for {}…", song.title);
                self.send_library(LibraryCommand::ScanReplayGain {
                    song_ids: vec![song.id],
                    album_mode: false,
                });
            }
            TrackAction::Details => {
                self.open_overlay(Overlay::Details(Box::new((**song).clone())), window, cx)
            }
        }
        cx.notify();
    }

    /// A collection in a list: with columns on pages of collections, plain among tracks.
    fn render_group_row(
        &mut self,
        row: Row,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Row::Group {
            title,
            subtitle,
            cover,
            page,
            stats,
        } = row
        else {
            return div().into_any_element();
        };
        let focus = self.collection_focus(
            &format!("table-{}-{index}", self.page_revision),
            super::super::scrolling::FocusTarget::Table(index),
            window,
            cx,
        );
        let palette = self.studio_palette();
        let compact = self.view().layout == Layout::Compact;
        let collections = self
            .view_kind()
            .is_some_and(|kind| kind.lists_collections());
        let table = collections.then(|| self.collection_columns(window));
        let artist = match &page {
            Page::Album(_, artist) => artist.clone(),
            _ => String::new(),
        };
        // Columns already say what the second line would.
        let subtitle = (!compact && (!collections || matches!(page, Page::Folder(_))))
            .then_some(subtitle)
            .or_else(|| {
                (!compact && table.is_some_and(|t| t.artist == 0.) && !artist.is_empty())
                    .then(|| artist.clone())
            });
        let activated = page.clone();
        let play_page = page.clone();
        let muted = cx.theme().muted_foreground;
        let mono = cx.theme().mono_font_family.clone();
        let number = |width: f32, text: String| {
            div()
                .w(px(width))
                .flex_shrink_0()
                .text_right()
                .font_family(mono.clone())
                .text_xs()
                .text_color(muted)
                .child(text)
        };
        let round = matches!(page, Page::Artist(_));
        let size = if compact { 24. } else { 38. };
        let mut element = div()
            .id(("group", index))
            .track_focus(&focus)
            .tab_stop(true)
            .key_context("CollectionCard")
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(format!("Open {title}"))
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(|d| d.border_color(cx.theme().primary))
            .on_action(
                cx.listener(move |this, _: &ActivateCollection, window, cx| {
                    this.navigate(activated.clone(), window, cx)
                }),
            )
            .w_full()
            .h(px(self.row_height()))
            .px_3()
            .rounded_lg()
            .flex()
            .items_center()
            .gap_3()
            .cursor_pointer()
            .hover(|s| s.bg(palette.card))
            .child(
                div()
                    .w(px(columns::ARTWORK))
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .child(row_artwork(cover, size, round, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(title.clone()),
                    )
                    .when_some(subtitle, |d, subtitle| {
                        d.child(div().truncate().text_xs().text_color(muted).child(subtitle))
                    }),
            );
        if let Some(table) = table {
            if table.artist > 0. {
                element = element.child(
                    div()
                        .w(px(table.artist))
                        .flex_shrink_0()
                        .truncate()
                        .text_xs()
                        .text_color(muted)
                        .child(artist),
                );
            }
            if table.year > 0. {
                let year = stats.year.map(|year| year.to_string());
                element = element.child(number(table.year, year.unwrap_or_default()));
            }
            for (width, value) in [
                (table.albums, stats.albums.to_string()),
                (table.tracks, stats.tracks.to_string()),
                (table.time, duration_label(stats.duration)),
                (
                    table.plays,
                    // A column of zeros says less than an empty one.
                    if stats.plays == 0 {
                        String::new()
                    } else {
                        stats.plays.to_string()
                    },
                ),
            ] {
                if width > 0. {
                    element = element.child(number(width, value));
                }
            }
        }
        element
            .child(
                Button::new(("group-play", index))
                    .ghost()
                    .size(px(24.))
                    .p_0()
                    .flex_shrink_0()
                    .rounded_full()
                    .icon(crate::ui::assets::Solid::Play.icon().size_3())
                    .accessibility_label(format!("Play {title}"))
                    .tooltip("Play")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.play_collection(&play_page, cx);
                    })),
            )
            .child(
                Icon::new(IconName::ChevronRight)
                    .size(px(14.))
                    .flex_shrink_0()
                    .text_color(muted.opacity(0.6)),
            )
            .on_click(
                cx.listener(move |this, _, window, cx| this.navigate(page.clone(), window, cx)),
            )
            .into_any_element()
    }

    pub(in crate::ui) fn render_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(row) = self.listed().get(index).cloned() else {
            return div().into_any_element();
        };
        match row {
            row @ Row::Group { .. } => self.render_group_row(row, index, window, cx),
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
                    // Copies and split albums are told apart by where they are.
                    Page::Issue(Issue::Duplicates | Issue::SplitAlbums) => song
                        .path
                        .parent()
                        .map(|folder| folder.display().to_string()),
                    _ if table.shows(Column::Artist) => None,
                    _ if table.shows(Column::Album) => Some(song.artist.clone()),
                    _ => Some(format!("{} · {}", song.artist, song.album)),
                };
                let compact = self.view().layout == Layout::Compact;
                let group = SharedString::from(format!("track-row-{index}"));
                let mut row = div()
                    .id(("track", index))
                    .group(group.clone())
                    .w_full()
                    .h(px(self.row_height()))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded_lg()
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
                                    song_index(self.listed(), index).unwrap_or(index) as u32 + 1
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
                    .when(self.row_artwork(), |row| {
                        row.child(cover_element(song.cover.clone(), 38., cx))
                    })
                    .child(
                        div()
                            .id(("track-title", index))
                            .flex_1()
                            .min_w_0()
                            .when(compact, |d| d.flex().items_baseline().gap_2())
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
                    .children(
                        table
                            .columns
                            .iter()
                            .map(|(column, width)| {
                                self.render_song_cell(&song, *column, *width, index, window, cx)
                            })
                            .collect::<Vec<_>>(),
                    )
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
                let mut actions = div()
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
                            .icon(player::favorite_icon(song.favorite, cx))
                            .accessibility_label(if song.favorite {
                                format!("Remove {} from favorites", song.title)
                            } else {
                                format!("Add {} to favorites", song.title)
                            })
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
                let playlist = match (&self.page, entry) {
                    (Page::Playlist(playlist), Some(entry)) => Some((*playlist, entry)),
                    _ => None,
                };
                if queue_index.is_some() || playlist.is_some() {
                    // The track menu has these too, so the keyboard skips them.
                    let mut arrange = div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_around()
                        .invisible()
                        .group_hover(group, |d| d.visible());
                    if table.reorder {
                        let last = self.rows.len().saturating_sub(1);
                        for (label, up, icon) in [
                            ("Move up", true, IconName::ChevronUp),
                            ("Move down", false, IconName::ChevronDown),
                        ] {
                            arrange = arrange.child(
                                Button::new((label, index))
                                    .ghost()
                                    .small()
                                    .tab_stop(false)
                                    .icon(Icon::new(icon))
                                    .accessibility_label(label)
                                    .tooltip(label)
                                    .disabled(index == if up { 0 } else { last })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.move_row(
                                            queue_index,
                                            playlist,
                                            if up { -1 } else { 1 },
                                            cx,
                                        );
                                    })),
                            );
                        }
                    }
                    let label = if playlist.is_some() {
                        "Remove from playlist"
                    } else {
                        "Remove from queue"
                    };
                    arrange = arrange.child(
                        Button::new(("remove", index))
                            .ghost()
                            .small()
                            .tab_stop(false)
                            .icon(Icon::new(IconName::X))
                            .accessibility_label(label)
                            .tooltip(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some((playlist, entry)) = playlist {
                                    this.remove_playlist_entry(playlist, entry);
                                } else if let Some(position) = queue_index {
                                    this.remove_from_queue(position);
                                }
                                cx.notify();
                            })),
                    );
                    actions = actions.child(arrange);
                }
                if self.can_reorder() {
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
                                    this.queue_changed();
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
                let build_menu =
                    Self::track_menu(menu_song, queue_index, playlist, self.can_reorder(), cx);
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

    fn move_row(
        &mut self,
        queue_index: Option<usize>,
        playlist: Option<(i64, i64)>,
        by: isize,
        cx: &mut Context<Self>,
    ) {
        if let Some(position) = queue_index {
            self.queue
                .move_to(position, position.saturating_add_signed(by));
            self.persist_queue();
            self.queue_changed();
        } else if let Some((playlist, entry)) = playlist {
            self.send_library(LibraryCommand::MoveEntry(playlist, entry, by));
        }
        cx.notify();
    }

    /// One optional column of a track row.
    fn render_song_cell(
        &self,
        song: &Song,
        column: Column,
        width: f32,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let cell = div().w(px(width)).flex_shrink_0().text_xs();
        let link = match column {
            Column::Artist => Some(("artist", song.artist.clone(), {
                Page::Artist(song.artist.clone())
            })),
            Column::Album => Some(("album", song.album.clone(), {
                Page::Album(song.album.clone(), song.album_artist.clone())
            })),
            Column::Genre => {
                let genre = song.split_genres().into_iter().next();
                Some((
                    "genre",
                    song.genre.clone(),
                    Page::Genre(genre.unwrap_or_else(|| "Unknown genre".into())),
                ))
            }
            _ => None,
        };
        if let Some((kind, text, page)) = link {
            let focus = self.collection_focus(
                &format!("track-{kind}-{}-{index}", self.page_revision),
                super::super::scrolling::FocusTarget::Table(index),
                window,
                cx,
            );
            let keyboard_page = page.clone();
            return cell
                .flex()
                .child(
                    div()
                        .id(SharedString::from(format!("track-{kind}-{index}")))
                        .track_focus(&focus)
                        .tab_index(0)
                        .key_context("CollectionCard")
                        .role(gpui_kit::accesskit::Role::Link)
                        .aria_label(format!("Open {text}"))
                        .focus(|d| d.text_color(cx.theme().primary))
                        .truncate()
                        .text_color(muted)
                        .hover(|d| d.text_color(cx.theme().foreground))
                        .cursor_pointer()
                        .child(text)
                        .on_action(
                            cx.listener(move |this, _: &ActivateCollection, window, cx| {
                                this.navigate(keyboard_page.clone(), window, cx)
                            }),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate(page.clone(), window, cx)
                        })),
                )
                .into_any_element();
        }
        if column == Column::Format {
            let palette = self.studio_palette();
            let hires = song.is_hires();
            return cell
                .flex()
                .justify_end()
                .child(
                    div()
                        .px_2()
                        .py(px(2.))
                        .rounded_full()
                        .bg(if hires { palette.gold_bg } else { palette.pill })
                        .font_family(cx.theme().mono_font_family.clone())
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if hires { palette.gold } else { muted })
                        .truncate()
                        .child(song.format_badge()),
                )
                .into_any_element();
        }
        let age = |time| mixdio_core::listening::age_label(time, mixdio_core::model::now());
        let text = match column {
            Column::Year => song.year.map(|year| year.to_string()),
            Column::Plays => (song.play_count > 0).then(|| song.play_count.to_string()),
            Column::LastPlayed => song.last_played.map(age),
            Column::Added => Some(age(song.added_at)),
            Column::Size => Some(format!(
                "{:.1} MB",
                song.details.file_size as f64 / 1_048_576.
            )),
            _ => None,
        };
        cell.text_right()
            .truncate()
            .font_family(cx.theme().mono_font_family.clone())
            .text_color(muted)
            .child(text.unwrap_or_default())
            .into_any_element()
    }

    /// One cell of a grid: a collection, or a track with its artwork.
    pub(in crate::ui) fn render_card(
        &self,
        index: usize,
        cell: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.listed().get(index).cloned() {
            Some(Row::Song {
                song,
                entry,
                queue_index,
            }) => self.render_song_card(index, song, entry, queue_index, cell, cx),
            Some(row) => self.render_collection_card(
                row,
                format!("card-{}-{index}", self.page_revision),
                scrolling::FocusTarget::Gallery(index),
                cell,
                window,
                cx,
            ),
            None => div().into_any_element(),
        }
    }

    /// A play button that appears over artwork while the pointer is on its card.
    fn hover_play(id: SharedString, group: SharedString, label: String) -> (Div, Button) {
        let holder = div()
            .absolute()
            .bottom_2()
            .right_2()
            .invisible()
            .group_hover(group, |d| d.visible());
        let button = Button::new(id)
            .primary()
            .rounded_full()
            .size(px(34.))
            .p_0()
            .icon(crate::ui::assets::Solid::Play.icon().size_4())
            .accessibility_label(label);
        (holder, button)
    }

    fn render_song_card(
        &self,
        index: usize,
        song: Arc<Song>,
        entry: Option<i64>,
        queue_index: Option<usize>,
        cell: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.studio_palette();
        let playing = match queue_index {
            Some(position) => self.queue.current_index() == Some(position),
            None => self.queue.current().is_some_and(|s| s.id == song.id),
        };
        let playlist = match (&self.page, entry) {
            (Page::Playlist(playlist), Some(entry)) => Some((*playlist, entry)),
            _ => None,
        };
        let group = SharedString::from(format!("song-card-{index}"));
        let (holder, play) = Self::hover_play(
            format!("song-card-play-{index}").into(),
            group.clone(),
            format!("Play {}", song.title),
        );
        let menu = Self::track_menu(
            Arc::clone(&song),
            queue_index,
            playlist,
            self.can_reorder(),
            cx,
        );
        div()
            .id(("song-card", index))
            .group(group)
            .w(px(cell))
            .flex_shrink_0()
            .p_2()
            .rounded_xl()
            .hover(|d| d.bg(palette.card))
            .child(
                div()
                    .relative()
                    .child(collection_artwork(
                        song.cover.clone(),
                        cell - 14.,
                        false,
                        cx,
                    ))
                    .child(
                        holder.child(play.on_click(cx.listener(move |this, _, window, cx| {
                            this.play_row(index, queue_index, window, cx);
                        }))),
                    ),
            )
            .child(
                div()
                    .mt_2()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .when(playing, |d| d.text_color(cx.theme().primary))
                    .child(song.title.clone()),
            )
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(song.artist.clone()),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() == 2 {
                    this.play_row(index, queue_index, window, cx);
                }
            }))
            .context_menu(menu)
            .into_any_element()
    }

    pub(in crate::ui) fn render_collection_card(
        &self,
        row: Row,
        key: String,
        target: scrolling::FocusTarget,
        cell: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Row::Group {
            title,
            subtitle,
            cover,
            page,
            ..
        } = row
        else {
            return div().into_any_element();
        };
        let artist = matches!(page, Page::Artist(_));
        let tile = cell - 14.;
        let artwork = if let Page::Playlist(id) = page {
            let covers = self
                .snapshot
                .overview
                .playlist_covers
                .get(&id)
                .map_or(&[][..], Vec::as_slice);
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
        let play_page = page.clone();
        let label = format!("{title}, {subtitle}");
        let palette = self.studio_palette();
        let group = SharedString::from(format!("group-{key}"));
        let (holder, play) = Self::hover_play(
            format!("play-{key}").into(),
            group.clone(),
            format!("Play {title}"),
        );
        div()
            .id(SharedString::from(key))
            .group(group)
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
            .w(px(cell))
            .flex_shrink_0()
            .p(px(6.))
            .rounded_xl()
            .cursor_pointer()
            .hover(|d| d.bg(palette.card))
            .active(|d| d.bg(palette.card_high))
            .child(
                div()
                    .relative()
                    .child(artwork)
                    .child(
                        holder.child(play.on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.play_collection(&play_page, cx);
                        }))),
                    ),
            )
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
