// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! What can be done with a track, a collection, or everything selected. Menus, the selection bar,
//! the keyboard, and dragging all name a [`Target`] and carry out the same [`Act`]s.

use super::*;

/// Where a track is shown, for actions on that place rather than on the track.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Place {
    pub queue_index: Option<usize>,
    /// Playlist and entry.
    pub playlist: Option<(i64, i64)>,
}

#[derive(Clone, Debug)]
pub(super) enum Target {
    Track(Arc<Song>, Place),
    Collection(Page),
    /// Whatever is selected when the action runs.
    Selection,
}

#[derive(Clone, Debug)]
pub(super) enum Act {
    Play,
    Shuffle,
    PlayNext,
    Enqueue,
    Radio,
    StopAfter,
    Favorite(bool),
    AddToPlaylist,
    Move(isize),
    Remove,
    Go(Page),
    Reveal,
    /// Add the folder of a track opened from outside the library.
    AddFolder(PathBuf),
    EditTags,
    EditLyrics,
    ReplayGain,
    Details,
    Rename,
    Duplicate,
    Export,
    SaveAsPlaylist,
    EditMix,
    Delete,
    Artwork,
    ResetArtwork,
}

/// Music on its way to a playlist or the queue.
#[derive(Clone)]
pub(super) struct Drag {
    pub target: Target,
    pub title: SharedString,
    pub count: usize,
}

impl Drag {
    pub fn preview(&self, grabbed: Point<Pixels>, _: &mut Window, cx: &mut App) -> Entity<Preview> {
        cx.new(|_| Preview {
            title: self.title.clone(),
            count: self.count,
            grabbed,
        })
    }
}

/// Follows the pointer while dragging.
pub(super) struct Preview {
    title: SharedString,
    count: usize,
    /// Where the entry was grabbed. The preview is placed as if it were the whole entry.
    grabbed: Point<Pixels>,
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = div()
            .max_w(px(280.))
            .px_3()
            .py_2()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .text_sm()
            .flex()
            .items_center()
            .gap_2()
            .child(Icon::new(IconName::Music).size_4())
            .child(div().min_w_0().truncate().child(self.title.clone()))
            .when(self.count > 1, |d| {
                d.child(
                    div()
                        .px_2()
                        .rounded_full()
                        .bg(cx.theme().primary)
                        .text_color(cx.theme().primary_foreground)
                        .text_xs()
                        .child(self.count.to_string()),
                )
            });
        div()
            .font_family(cx.theme().font_family.clone())
            .pl(self.grabbed.x + px(14.))
            .pt(self.grabbed.y + px(10.))
            .flex()
            .child(label)
    }
}

type Entry = (SharedString, Act);

fn entry(label: impl Into<SharedString>, act: Act) -> Entry {
    (label.into(), act)
}

/// Groups of menu entries for one track.
fn track_entries(song: &Song, place: Place, movable: bool, current: bool) -> Vec<Vec<Entry>> {
    let mut play = vec![
        entry("Play next", Act::PlayNext),
        entry("Add to queue", Act::Enqueue),
        entry("Start radio", Act::Radio),
    ];
    if current {
        play.push(entry("Stop after this track", Act::StopAfter));
    } else {
        play.insert(0, entry("Play", Act::Play));
    }
    let mut keep = vec![
        if song.favorite {
            entry("Remove from favorites", Act::Favorite(false))
        } else {
            entry("Add to favorites", Act::Favorite(true))
        },
        entry("Add to playlist…", Act::AddToPlaylist),
    ];
    if movable {
        keep.push(entry("Move up", Act::Move(-1)));
        keep.push(entry("Move down", Act::Move(1)));
    }
    if place.playlist.is_some() {
        keep.push(entry("Remove from playlist", Act::Remove));
    } else if place.queue_index.is_some() {
        keep.push(entry("Remove from queue", Act::Remove));
    }
    let mut go = vec![entry(
        "Go to album",
        Act::Go(Page::Album(song.album.clone(), song.album_artist.clone())),
    )];
    let artists = song.split_artists();
    let several = artists.len() > 1;
    // Compilations can credit dozens of people.
    go.extend(artists.into_iter().take(5).map(|artist| {
        let label = if several {
            format!("Go to {artist}")
        } else {
            "Go to artist".into()
        };
        entry(label, Act::Go(Page::Artist(artist)))
    }));
    go.push(entry("Show in folder", Act::Reveal));
    vec![
        play,
        keep,
        go,
        vec![
            entry("Edit tags", Act::EditTags),
            entry("Edit lyrics", Act::EditLyrics),
            entry("Scan ReplayGain", Act::ReplayGain),
            entry("Track details", Act::Details),
        ],
    ]
}

/// Groups of menu entries for a track the library does not have.
fn outside_entries(song: &Song, place: Place, current: bool) -> Vec<Vec<Entry>> {
    let mut groups = track_entries(song, place, place.queue_index.is_some(), current);
    for group in &mut groups {
        group.retain(|(_, act)| {
            !matches!(
                act,
                Act::Favorite(_)
                    | Act::AddToPlaylist
                    | Act::Go(_)
                    | Act::EditTags
                    | Act::EditLyrics
                    | Act::ReplayGain
            )
        });
    }
    if let Some(folder) = song.audio_path().parent() {
        let name = folder
            .file_name()
            .unwrap_or(folder.as_os_str())
            .to_string_lossy();
        groups[2].insert(
            0,
            entry(
                format!("Add folder {name} to library"),
                Act::AddFolder(folder.to_path_buf()),
            ),
        );
    }
    groups.retain(|group| !group.is_empty());
    groups
}

/// Groups of menu entries for a page that holds tracks.
fn collection_entries(page: &Page, custom_artwork: bool) -> Vec<Vec<Entry>> {
    let mut groups = vec![
        vec![
            entry("Play", Act::Play),
            entry("Shuffle", Act::Shuffle),
            entry("Play next", Act::PlayNext),
            entry("Add to queue", Act::Enqueue),
        ],
        vec![entry("Add to playlist…", Act::AddToPlaylist)],
    ];
    let artwork = |group: &mut Vec<Entry>| {
        group.push(entry("Choose artwork…", Act::Artwork));
        if custom_artwork {
            group.push(entry("Reset artwork", Act::ResetArtwork));
        }
    };
    match page {
        Page::Album(_, artist) => {
            groups[1].push(entry("Add tracks to favorites", Act::Favorite(true)));
            let artist = mixdio_core::model::split_multi_value(artist)
                .into_iter()
                .next();
            let mut go = Vec::new();
            if let Some(artist) = artist {
                go.push(entry("Go to artist", Act::Go(Page::Artist(artist))));
            }
            go.push(entry("Show in folder", Act::Reveal));
            groups.push(go);
            groups.push(vec![
                entry("Edit album tags", Act::EditTags),
                entry("Scan ReplayGain", Act::ReplayGain),
            ]);
        }
        Page::Artist(_) => {
            let mut group = Vec::new();
            artwork(&mut group);
            groups.push(group);
        }
        Page::Playlist(_) => {
            let mut group = vec![
                entry("Rename…", Act::Rename),
                entry("Duplicate", Act::Duplicate),
                entry("Export M3U…", Act::Export),
            ];
            artwork(&mut group);
            groups.push(group);
            groups.push(vec![entry("Delete playlist…", Act::Delete)]);
        }
        Page::SmartPlaylist(id) => {
            groups[1].push(entry("Save as playlist", Act::SaveAsPlaylist));
            if !id.starts_with("builtin:") {
                groups.push(vec![
                    entry("Edit mix…", Act::EditMix),
                    entry("Delete mix", Act::Delete),
                ]);
            }
        }
        Page::Folder(_) => groups.push(vec![
            entry("Open in file manager", Act::Reveal),
            entry("Scan ReplayGain", Act::ReplayGain),
        ]),
        _ => {}
    }
    groups
}

/// Groups of menu entries for several things at once.
fn selection_entries(removable: Option<&'static str>) -> Vec<Vec<Entry>> {
    let mut keep = vec![
        entry("Add to playlist…", Act::AddToPlaylist),
        entry("Add to favorites", Act::Favorite(true)),
        entry("Remove from favorites", Act::Favorite(false)),
    ];
    keep.extend(removable.map(|label| entry(label, Act::Remove)));
    vec![
        vec![
            entry("Play", Act::Play),
            entry("Shuffle", Act::Shuffle),
            entry("Play next", Act::PlayNext),
            entry("Add to queue", Act::Enqueue),
        ],
        keep,
        vec![
            entry("Edit tags together", Act::EditTags),
            entry("Scan ReplayGain", Act::ReplayGain),
        ],
    ]
}

impl MusicApp {
    /// A menu that applies its entries to a target. Entries are worked out when it opens, because
    /// every visible row has a menu and hardly any are used.
    fn menu_of<E: Fn(&Self) -> Vec<Vec<Entry>> + Clone + 'static>(
        target: Target,
        entries: E,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + Clone + 'static + use<E>
    {
        let view = cx.entity().downgrade();
        move |menu: PopupMenu, _: &mut Window, cx: &mut Context<PopupMenu>| {
            let groups = view
                .upgrade()
                .map_or_else(Vec::new, |view| entries(view.read(cx)));
            let mut menu = menu.scrollable(true).max_h(px(520.));
            for (index, group) in groups.into_iter().enumerate() {
                if index > 0 {
                    menu = menu.separator();
                }
                for (label, act) in group {
                    let (view, target) = (view.clone(), target.clone());
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.act(act.clone(), &target, window, cx);
                        });
                    }));
                }
            }
            menu
        }
    }

    /// Menu of a track. A track that is part of a larger selection speaks for all of it.
    pub(in crate::ui) fn track_menu(
        &self,
        song: &Arc<Song>,
        place: Place,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + Clone + 'static + use<>
    {
        let several = selected && self.selection.len() > 1;
        let song = Arc::clone(song);
        let target = if several {
            Target::Selection
        } else {
            Target::Track(Arc::clone(&song), place)
        };
        let entries = move |this: &Self| {
            if several {
                return selection_entries(this.removable_label());
            }
            // The queue always has its own order, wherever its tracks are shown.
            let movable =
                place.queue_index.is_some() || (place.playlist.is_some() && this.can_reorder());
            let current = match place.queue_index {
                Some(index) => this.queue.current_index() == Some(index),
                None => this
                    .queue
                    .current()
                    .is_some_and(|other| other.id == song.id),
            };
            let current = current && this.is_playing;
            if song.is_outside() {
                outside_entries(&song, place, current)
            } else {
                track_entries(&song, place, movable, current)
            }
        };
        Self::menu_of(target, entries, cx)
    }

    pub(in crate::ui) fn collection_menu(
        &self,
        page: &Page,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + Clone + 'static + use<>
    {
        let several = selected && self.selection.len() > 1;
        let page = page.clone();
        let target = if several {
            Target::Selection
        } else {
            Target::Collection(page.clone())
        };
        let entries = move |this: &Self| {
            if several {
                return selection_entries(this.removable_label());
            }
            let artwork = &this.snapshot.artwork;
            let custom = artwork_key(&page).is_some_and(|key| artwork.contains_key(&key));
            collection_entries(&page, custom)
        };
        Self::menu_of(target, entries, cx)
    }

    pub(in crate::ui) fn selection_menu(
        &self,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + Clone + 'static + use<>
    {
        let entries = |this: &Self| selection_entries(this.removable_label());
        Self::menu_of(Target::Selection, entries, cx)
    }

    /// What removing means on this page, if anything.
    pub(in crate::ui) fn removable_label(&self) -> Option<&'static str> {
        match self.page {
            Page::Playlist(_) => Some("Remove from playlist"),
            Page::Queue => Some("Remove from queue"),
            _ => None,
        }
    }

    /// Every track of a page, in the order the page shows them. A folder includes its subfolders.
    pub(in crate::ui) fn songs_of(&self, page: &Page) -> Vec<Arc<Song>> {
        if let Page::Folder(folder) = page {
            let mut songs: Vec<_> = self
                .snapshot
                .songs
                .iter()
                .filter(|song| song.path.starts_with(folder))
                .cloned()
                .collect();
            songs.sort_by_cached_key(|song| {
                mixdio_core::text::natural_key(&song.path.to_string_lossy())
            });
            return songs;
        }
        visible_songs(&build_rows(
            &self.snapshot,
            page,
            "",
            &self.queue,
            &self.preferences,
        ))
    }

    pub(in crate::ui) fn target_songs(&self, target: &Target) -> Vec<Arc<Song>> {
        match target {
            Target::Track(song, _) => vec![Arc::clone(song)],
            Target::Collection(page) if *page == self.page => self.page_songs(),
            Target::Collection(page) => self.songs_of(page),
            Target::Selection => self.selected_songs(),
        }
    }

    /// Every track the current page stands for, with its filter applied.
    pub(in crate::ui) fn page_songs(&self) -> Vec<Arc<Song>> {
        if self.page == Page::Search {
            return self.visible_songs();
        }
        let mut songs = Vec::new();
        for row in &self.rows {
            match row {
                Row::Song { song, .. } => songs.push(Arc::clone(song)),
                Row::Group { page, .. } => songs.extend(self.songs_of(page)),
                Row::Heading(_) => {}
            }
        }
        songs
    }

    pub(in crate::ui) fn act(
        &mut self,
        act: Act,
        target: &Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match act {
            Act::Play => match target {
                Target::Track(song, place) => self.play_track(song, *place),
                _ => self.play_songs(self.target_songs(target), false, cx),
            },
            Act::Shuffle => self.play_songs(self.target_songs(target), true, cx),
            Act::PlayNext => self.play_next(self.target_songs(target)),
            Act::Enqueue => self.enqueue(None, self.target_songs(target)),
            Act::Radio => {
                if let Target::Track(song, _) = target {
                    self.start_radio(Arc::clone(song));
                }
            }
            Act::StopAfter => self.stop_after_track(),
            Act::Favorite(on) => {
                let songs = self.target_songs(target);
                let Some(ids) = self.library_ids(&songs) else {
                    return cx.notify();
                };
                if ids.len() > 1 {
                    let count = count_label(ids.len(), "track");
                    self.status = if on {
                        format!("Added {count} to favorites.")
                    } else {
                        format!("Removed {count} from favorites.")
                    };
                }
                self.send_library(LibraryCommand::SetFavorites(ids, on));
            }
            Act::AddToPlaylist => {
                let songs = self.target_songs(target);
                if let Some(ids) = self.library_ids(&songs) {
                    self.choose_playlist(ids, window, cx);
                }
            }
            Act::Move(by) => {
                if let Target::Track(_, place) = target {
                    self.move_row(*place, by, cx);
                }
            }
            Act::Remove => match target {
                Target::Track(_, place) => self.remove_place(*place),
                Target::Selection => self.remove_selected(),
                Target::Collection(_) => {}
            },
            Act::Go(page) => self.navigate(page, window, cx),
            Act::Reveal => match target {
                Target::Collection(Page::Folder(folder)) => cx.reveal_path(folder),
                _ => {
                    if let Some(song) = self.target_songs(target).first() {
                        cx.reveal_path(song.audio_path());
                    }
                }
            },
            Act::AddFolder(folder) => {
                self.library.cancel.store(false, Ordering::Relaxed);
                self.scanning = true;
                self.send_library(LibraryCommand::AddFolderAndScan(folder));
            }
            Act::EditTags => self.edit_tags(target, window, cx),
            Act::EditLyrics => {
                if let Target::Track(song, _) = target
                    && self.library_ids(std::slice::from_ref(song)).is_some()
                {
                    self.navigate(Page::LyricsEditor(song.id), window, cx);
                }
            }
            Act::ReplayGain => {
                let songs = self.target_songs(target);
                let Some(song_ids) = self.library_ids(&songs) else {
                    return cx.notify();
                };
                if song_ids.is_empty() || self.scanning || self.rg_progress.is_some() {
                    self.status = "Wait for the current scan to finish.".into();
                } else {
                    self.library.cancel.store(false, Ordering::Relaxed);
                    self.status = format!(
                        "Scanning ReplayGain for {}…",
                        count_label(song_ids.len(), "track")
                    );
                    self.send_library(LibraryCommand::ScanReplayGain {
                        album_mode: !matches!(target, Target::Track(..)),
                        song_ids,
                    });
                }
            }
            Act::Details => {
                if let Target::Track(song, _) = target {
                    self.open_overlay(Overlay::Details(Box::new((**song).clone())), window, cx);
                }
            }
            Act::Rename
            | Act::Duplicate
            | Act::Export
            | Act::SaveAsPlaylist
            | Act::EditMix
            | Act::Delete
            | Act::Artwork
            | Act::ResetArtwork => {
                if let Target::Collection(page) = target {
                    self.manage_collection(&act, page, window, cx);
                }
            }
        }
        cx.notify();
    }

    fn manage_collection(
        &mut self,
        act: &Act,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (act, page) {
            (Act::Rename, Page::Playlist(id)) => {
                let name = self.playlist_label(*id);
                self.playlist_name
                    .update(cx, |input, cx| input.set_value(name, window, cx));
                self.open_overlay(Overlay::RenamePlaylist(*id), window, cx);
            }
            (Act::Duplicate, Page::Playlist(id)) => {
                let name = format!("{} copy", self.playlist_label(*id));
                let songs = self
                    .snapshot
                    .playlists
                    .iter()
                    .find(|playlist| playlist.id == *id)
                    .map(|playlist| playlist.entries.iter().map(|e| e.song_id).collect())
                    .unwrap_or_default();
                self.status = format!("Created {name}.");
                self.send_library(LibraryCommand::CreatePlaylistWith {
                    name,
                    songs,
                    cover: self
                        .snapshot
                        .artwork
                        .get(&format!("playlist:{id}"))
                        .cloned(),
                });
            }
            (Act::SaveAsPlaylist, page) => {
                let songs = self.songs_of(page).iter().map(|song| song.id).collect();
                let name = self.page_title(page);
                self.status = format!("Saved {name} as a playlist.");
                self.send_library(LibraryCommand::CreatePlaylistWith {
                    name,
                    songs,
                    cover: None,
                });
            }
            (Act::Export, Page::Playlist(id)) => {
                self.pick_file(file_tasks::FileTask::ExportPlaylist(*id, true));
            }
            (Act::EditMix, Page::SmartPlaylist(id)) => {
                self.edit_smart_mix(Some(id.clone()), String::new(), window, cx);
            }
            (Act::Delete, Page::Playlist(id)) => {
                self.open_overlay(Overlay::DeletePlaylist(*id), window, cx);
            }
            (Act::Delete, Page::SmartPlaylist(id)) => {
                self.delete_smart_mix(id);
                if self.page == *page {
                    self.navigate(Page::Home, window, cx);
                }
            }
            (Act::Artwork, page) => {
                if let Some(key) = artwork_key(page) {
                    self.pick_file(file_tasks::FileTask::Artwork(key));
                }
            }
            (Act::ResetArtwork, page) => {
                if let Some(key) = artwork_key(page) {
                    self.send_library(LibraryCommand::SetArtwork(key, None));
                }
            }
            _ => {}
        }
    }

    fn playlist_label(&self, id: i64) -> String {
        self.page_title(&Page::Playlist(id))
    }

    fn edit_tags(&mut self, target: &Target, window: &mut Window, cx: &mut Context<Self>) {
        let mut songs = self.target_songs(target);
        if self.library_ids(&songs).is_none() {
            return;
        }
        songs.retain(|song| !song.is_outside());
        // Sheets define their tracks, so there is no file of their own to write to.
        let ids: Vec<_> = songs
            .iter()
            .filter(|song| !song.is_cue_track())
            .map(|song| song.id)
            .collect();
        match ids[..] {
            [] if songs.is_empty() => {}
            [] => {
                self.status =
                    "CUE tracks are defined by their .cue sheet and cannot be edited.".into();
            }
            [id] => self.open_metadata(id, window, cx),
            _ => self.navigate(Page::BatchMetadata(ids), window, cx),
        }
    }

    /// Play a track where it is: from its list, from its place in the queue, or by itself.
    fn play_track(&mut self, song: &Arc<Song>, place: Place) {
        if let Some(index) = place.queue_index {
            self.queue.select(index);
        } else {
            let songs = self.visible_songs();
            let index = match place.playlist {
                Some((_, entry)) => self
                    .rows
                    .iter()
                    .filter(|row| matches!(row, Row::Song { .. }))
                    .position(|row| matches!(row, Row::Song { entry: Some(e), .. } if *e == entry)),
                None => songs.iter().position(|other| other.id == song.id),
            };
            match index {
                Some(index) => self.queue.replace(songs, index),
                None => self.queue.replace(vec![Arc::clone(song)], 0),
            }
        }
        self.load_current();
        self.queue_changed();
    }

    pub(in crate::ui) fn play_next(&mut self, songs: Vec<Arc<Song>>) {
        self.status = match &songs[..] {
            [] => "There is nothing to play here.".into(),
            [song] => format!("{} plays next.", song.title),
            _ => format!("{} play next.", count_label(songs.len(), "track")),
        };
        self.queue.play_all_next(songs);
        self.persist_queue();
        self.queue_changed();
    }

    /// Add to the end of the queue, or at a place in it.
    pub(in crate::ui) fn enqueue(&mut self, at: Option<usize>, songs: Vec<Arc<Song>>) {
        self.status = match &songs[..] {
            [] => "There is nothing to add here.".into(),
            [song] => format!("Added {} to the queue.", song.title),
            _ => format!("Added {} to the queue.", count_label(songs.len(), "track")),
        };
        let at = at.unwrap_or(self.queue.len());
        self.queue.insert_at(at, songs);
        self.persist_queue();
        self.queue_changed();
    }

    /// Add tracks to a playlist and say so.
    pub(in crate::ui) fn add_to_playlist(&mut self, playlist: i64, songs: Vec<i64>) {
        if songs.is_empty() {
            self.status = "There is nothing to add here.".into();
            return;
        }
        self.status = format!(
            "Added {} to {}.",
            count_label(songs.len(), "track"),
            self.playlist_label(playlist)
        );
        self.send_library(LibraryCommand::AddManyToPlaylist(playlist, songs));
    }

    fn choose_playlist(&mut self, songs: Vec<i64>, window: &mut Window, cx: &mut Context<Self>) {
        if songs.is_empty() {
            self.status = "There is nothing to add here.".into();
            return;
        }
        self.playlist_name
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.open_overlay(Overlay::AddToPlaylist(songs), window, cx);
    }

    pub(in crate::ui) fn remove_place(&mut self, place: Place) {
        if let Some((playlist, entry)) = place.playlist {
            self.remove_playlist_entries(playlist, &[entry]);
        } else if let Some(index) = place.queue_index {
            self.remove_from_queue(&[index]);
        }
    }

    pub(in crate::ui) fn move_row(&mut self, place: Place, by: isize, cx: &mut Context<Self>) {
        if let Some(position) = place.queue_index {
            self.queue
                .move_to(position, position.saturating_add_signed(by));
            self.persist_queue();
            self.queue_changed();
        } else if let Some((playlist, entry)) = place.playlist {
            self.send_library(LibraryCommand::MoveEntry(playlist, entry, by));
        }
        cx.notify();
    }

    /// Drop music on a place in the queue, or at its end.
    pub(in crate::ui) fn drop_on_queue(&mut self, drag: &Drag, at: Option<usize>) {
        if let Target::Track(
            _,
            Place {
                queue_index: Some(from),
                ..
            },
        ) = drag.target
        {
            // Already there, so this only changes its place.
            let to = at.unwrap_or(self.queue.len().saturating_sub(1));
            if from != to {
                self.queue.move_to(from, to);
                self.persist_queue();
                self.queue_changed();
            }
        } else {
            self.enqueue(at, self.target_songs(&drag.target));
        }
    }

    /// Drop music on a playlist, or on one of its entries.
    pub(in crate::ui) fn drop_on_playlist(
        &mut self,
        drag: &Drag,
        playlist: i64,
        entry: Option<i64>,
    ) {
        let entries = |id: i64| {
            let playlist = self.snapshot.playlists.iter().find(|p| p.id == id);
            playlist.map_or(&[][..], |playlist| &playlist.entries[..])
        };
        let at = entry.and_then(|entry| entries(playlist).iter().position(|e| e.id == entry));
        match drag.target {
            Target::Track(
                _,
                Place {
                    playlist: Some((from, moved)),
                    ..
                },
            ) if from == playlist && at.is_some() => {
                let source = entries(playlist).iter().position(|e| e.id == moved);
                if let (Some(source), Some(at)) = (source, at)
                    && source != at
                {
                    let by = at as isize - source as isize;
                    self.send_library(LibraryCommand::MoveEntry(playlist, moved, by));
                }
            }
            _ => {
                let songs = self.target_songs(&drag.target);
                let Some(songs) = self.library_ids(&songs) else {
                    return;
                };
                match at {
                    Some(at) => {
                        for (offset, song) in songs.into_iter().enumerate() {
                            self.send_library(LibraryCommand::InsertEntry {
                                playlist,
                                song,
                                index: at + offset,
                            });
                        }
                    }
                    None => self.add_to_playlist(playlist, songs),
                }
            }
        }
    }
}

/// Key of artwork chosen for a page instead of its first cover.
pub(super) fn artwork_key(page: &Page) -> Option<String> {
    match page {
        Page::Artist(name) => Some(format!("artist:{name}")),
        Page::Playlist(id) => Some(format!("playlist:{id}")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // The interface toolkit exports a `test` attribute of its own.
    use core::prelude::v1::test;

    fn labels(groups: Vec<Vec<Entry>>) -> Vec<String> {
        assert!(groups.iter().all(|group| !group.is_empty()));
        groups
            .into_iter()
            .flatten()
            .map(|(label, _)| label.to_string())
            .collect()
    }

    #[test]
    fn every_collection_can_be_played_queued_and_kept() {
        for page in [
            Page::Album("Album".into(), "Artist".into()),
            Page::Artist("Artist".into()),
            Page::Genre("Genre".into()),
            Page::Playlist(1),
            Page::SmartPlaylist("builtin:daily".into()),
            Page::SmartPlaylist("mine".into()),
            Page::Folder("/music".into()),
            Page::Library,
        ] {
            let labels = labels(collection_entries(&page, true));
            for action in [
                "Play",
                "Shuffle",
                "Play next",
                "Add to queue",
                "Add to playlist…",
            ] {
                assert!(
                    labels.iter().any(|label| label == action),
                    "{page:?}: {action}"
                );
            }
        }
    }

    #[test]
    fn built_in_mixes_cannot_be_deleted() {
        let builtin = labels(collection_entries(
            &Page::SmartPlaylist("builtin:daily".into()),
            false,
        ));
        assert!(!builtin.iter().any(|label| label.contains("Delete")));
        let custom = labels(collection_entries(
            &Page::SmartPlaylist("mine".into()),
            false,
        ));
        assert!(custom.iter().any(|label| label == "Delete mix"));
    }

    #[test]
    fn track_menus_offer_what_their_place_allows() {
        let song = Song {
            artist: "First; Second".into(),
            ..Default::default()
        };
        let library = labels(track_entries(&song, Place::default(), false, false));
        assert!(
            !library
                .iter()
                .any(|label| label.starts_with("Remove") || label.starts_with("Move"))
        );
        assert!(
            library.contains(&"Go to First".into()) && library.contains(&"Go to Second".into())
        );
        let queued = Place {
            queue_index: Some(0),
            playlist: None,
        };
        let queued = labels(track_entries(&song, queued, true, true));
        for action in ["Remove from queue", "Move up", "Stop after this track"] {
            assert!(queued.iter().any(|label| label == action), "{action}");
        }
    }
}
