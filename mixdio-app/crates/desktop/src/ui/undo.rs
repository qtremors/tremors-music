// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Take back the most recent removal from a playlist, the queue, or smart mixes.

use super::*;
use mixdio_core::smart::SmartPlaylist;

enum Action {
    Playlist {
        name: String,
        songs: Vec<i64>,
        cover: Option<PathBuf>,
    },
    Entry {
        playlist: i64,
        song: i64,
        index: usize,
    },
    /// The queue and the position within its current track.
    Queue(Box<Queue>, f64),
    SmartMix(usize, SmartPlaylist),
}

/// The last change that can be taken back.
pub(super) struct Undo {
    action: Action,
    /// Shown when the change was made. The Undo button accompanies this notice.
    message: String,
}

impl MusicApp {
    fn remember(&mut self, action: Action, message: String) {
        self.status.clone_from(&message);
        self.undo = Some(Undo { action, message });
    }

    /// Whether the visible notice describes a change that can still be taken back.
    pub(in crate::ui) fn can_undo_notice(&self) -> bool {
        self.undo
            .as_ref()
            .is_some_and(|undo| undo.message == self.status)
    }

    pub(in crate::ui) fn delete_playlist(&mut self, id: i64) {
        let Some(playlist) = self.snapshot.playlists.iter().find(|p| p.id == id) else {
            return;
        };
        let action = Action::Playlist {
            name: playlist.name.clone(),
            songs: playlist.entries.iter().map(|entry| entry.song_id).collect(),
            cover: self
                .snapshot
                .artwork
                .get(&format!("playlist:{id}"))
                .cloned(),
        };
        let message = format!("Deleted playlist {}.", playlist.name);
        self.send_library(LibraryCommand::DeletePlaylist(id));
        self.remember(action, message);
    }

    pub(in crate::ui) fn remove_playlist_entry(&mut self, playlist_id: i64, entry_id: i64) {
        let Some(playlist) = self.snapshot.playlists.iter().find(|p| p.id == playlist_id) else {
            return;
        };
        let Some(index) = playlist.entries.iter().position(|e| e.id == entry_id) else {
            return;
        };
        let song = playlist.entries[index].song_id;
        let title = self
            .snapshot
            .songs
            .iter()
            .find(|s| s.id == song)
            .map_or("a track", |s| s.title.as_str());
        let message = format!("Removed {title} from {}.", playlist.name);
        self.send_library(LibraryCommand::RemoveEntry(entry_id));
        self.remember(
            Action::Entry {
                playlist: playlist_id,
                song,
                index,
            },
            message,
        );
    }

    pub(in crate::ui) fn delete_smart_mix(&mut self, id: &str) {
        let mixes = &mut self.preferences.smart_playlists;
        let Some(index) = mixes.iter().position(|mix| mix.id == id) else {
            return;
        };
        let mix = mixes.remove(index);
        let message = format!("Deleted smart mix {}.", mix.name);
        self.persist_modes();
        self.remember(Action::SmartMix(index, mix), message);
    }

    /// Keep the queue as it is now, before a change described by `message`.
    pub(in crate::ui) fn remember_queue(&mut self, message: String) {
        if self.queue.is_empty() {
            self.status = message;
        } else {
            self.remember(
                Action::Queue(Box::new(self.queue.clone()), self.position),
                message,
            );
        }
    }

    pub(in crate::ui) fn undo_last(&mut self) {
        let Some(undo) = self.undo.take() else {
            self.status = "Nothing to undo.".into();
            return;
        };
        match undo.action {
            Action::Playlist { name, songs, cover } => {
                self.status = format!("Restored playlist {name}.");
                self.send_library(LibraryCommand::CreatePlaylistWith { name, songs, cover });
            }
            Action::Entry {
                playlist,
                song,
                index,
            } => {
                self.status = "Put the track back.".into();
                self.send_library(LibraryCommand::InsertEntry {
                    playlist,
                    song,
                    index,
                });
            }
            Action::Queue(queue, position) => {
                self.restore_queue(*queue, position);
                self.status = "Restored the queue.".into();
            }
            Action::SmartMix(index, mix) => {
                self.status = format!("Restored smart mix {}.", mix.name);
                let mixes = &mut self.preferences.smart_playlists;
                mixes.insert(index.min(mixes.len()), mix);
                self.persist_modes();
            }
        }
    }

    /// Bring back a queue without interrupting the track that plays now.
    fn restore_queue(&mut self, mut saved: Queue, position: f64) {
        saved.repeat = self.queue.repeat;
        // Tracks may have left the library or changed since.
        let same_track = !saved.reconcile(&self.snapshot.songs);
        let playing = self
            .queue
            .current()
            .filter(|_| self.is_playing || self.loading)
            .map(|song| song.id);
        match playing {
            Some(id) => {
                let same_place = saved
                    .current_index()
                    .filter(|index| saved.get(*index).is_some_and(|song| song.id == id));
                let index = same_place.or_else(|| {
                    (0..saved.len()).find(|index| saved.get(*index).is_some_and(|s| s.id == id))
                });
                if let Some(index) = index {
                    saved.select(index);
                    self.queue = saved;
                } else {
                    for song in saved.ordered() {
                        self.queue.append(song);
                    }
                }
            }
            None => {
                self.queue = saved;
                self.stop();
                if same_track {
                    self.position = position;
                }
            }
        }
        self.persist_modes();
        self.queue_changed();
    }
}
