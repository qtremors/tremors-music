// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Record listening as playback progresses, and continue with similar music.

use super::*;
use mixdio_core::{listening::Listen, model::now, radio};
use std::collections::HashSet;

/// Tracks in a new radio queue, including the one it starts from.
const RADIO_TRACKS: usize = 50;
/// Tracks added each time the queue is about to run out.
const AUTOPLAY_TRACKS: usize = 20;

impl MusicApp {
    fn record_listen(&mut self, listen: Option<Listen>) {
        if let Some(listen) = listen
            && self.preferences.remember_listening
            // Files opened from outside the library have no history.
            && listen.song_id >= 0
        {
            self.send_library(LibraryCommand::Listened(listen));
            if self.page == Page::Listening {
                self.refresh_report();
            }
        }
    }

    pub(in crate::ui) fn track_started(&mut self, song_id: i64) {
        let finished = self
            .tracker
            .start(song_id, self.duration, self.position, now());
        self.record_listen(finished);
        // Extending at the start of the last track lets it lead into the next without a gap.
        if self.queue.at_end() {
            self.extend_queue();
        }
    }

    pub(in crate::ui) fn track_progressed(&mut self, position: f64) {
        if let Some(id) = self.tracker.advance(position)
            && self.preferences.remember_listening
            && id >= 0
        {
            self.send_library(LibraryCommand::Played(id));
        }
    }

    pub(in crate::ui) fn track_finished(&mut self) {
        let finished = self.tracker.finish();
        self.record_listen(finished);
    }

    /// Add similar music after the last track when autoplay is on.
    pub(in crate::ui) fn extend_queue(&mut self) {
        if !self.preferences.autoplay {
            return;
        }
        let Some(seed) = self.queue.current().cloned() else {
            return;
        };
        let avoid: HashSet<i64> = self.queue.ordered().iter().map(|song| song.id).collect();
        let songs = radio::mix(&self.snapshot.songs, &seed, &avoid, AUTOPLAY_TRACKS);
        if songs.is_empty() {
            return;
        }
        for song in songs {
            self.queue.append(song);
        }
        self.persist_queue();
        self.queue_changed();
    }

    /// Replace what comes next with music like `seed`, playing it first unless it already plays.
    pub(in crate::ui) fn start_radio(&mut self, seed: Arc<Song>) {
        let songs = radio::mix(
            &self.snapshot.songs,
            &seed,
            &HashSet::from([seed.id]),
            RADIO_TRACKS - 1,
        );
        if songs.is_empty() {
            self.status = "Add more music to start a radio from this track.".into();
            return;
        }
        self.remember_queue(format!("Started radio from {}.", seed.title));
        let playing = (self.is_playing || self.loading)
            && self
                .queue
                .current()
                .is_some_and(|current| current.id == seed.id);
        if playing {
            self.queue.clear_upcoming();
            for song in songs {
                self.queue.append(song);
            }
            self.persist_queue();
        } else {
            // The mix is already varied, so shuffling it again only separates it from its seed.
            self.queue.set_shuffle(false);
            self.queue
                .replace([seed].into_iter().chain(songs).collect::<Vec<_>>(), 0);
            self.save_preferences();
            self.load_current();
        }
        self.queue_changed();
    }

    /// Ask for the figures behind the open page. The answer arrives as an event.
    pub(in crate::ui) fn refresh_report(&mut self) {
        match self.page {
            Page::Listening => {
                self.send_library(LibraryCommand::ListeningReport(self.listening_period))
            }
            Page::CheckUp => self.send_library(LibraryCommand::CheckUp),
            _ => {}
        }
    }
}
