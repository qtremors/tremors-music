// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Playback transitions and persistence of queue state.

use super::*;

impl MusicApp {
    pub(in crate::ui) fn cache_lyrics(&mut self) {
        let source = self
            .queue
            .current()
            .map(|song| (song.id, song.details.lyrics.clone()));
        if source == self.lyrics_source {
            return;
        }
        let text = source.as_ref().map_or("", |(_, text)| text.as_str());
        self.lyric_lines = Arc::new(parse_lrc(text));
        self.lyric_plain_lines = Arc::new(text.lines().map(str::to_owned).collect());
        let count = if self.lyric_lines.is_empty() {
            self.lyric_plain_lines.len()
        } else {
            self.lyric_lines.len()
        };
        self.lyrics_scroll.reset(count);
        self.lyrics_source = source;
        self.lyric_index = None;
        self.lyric_follow = true;
        self.drawer_line = None;
        self.drawer_scroll.set_offset(Default::default());
    }

    /// Keep the current line in view in the side panel, unless the listener scrolled it away.
    /// Returns whether the highlighted line changed.
    pub(in crate::ui) fn follow_drawer_lyrics(&mut self) -> bool {
        /// Earlier lines kept above the current one.
        const CONTEXT: usize = 4;
        if self.right_drawer != Some(RightDrawer::Lyrics) {
            self.drawer_line = None;
            return false;
        }
        let active = active_line(&self.lyric_lines, self.lyric_position());
        if active == self.drawer_line {
            return false;
        }
        let following = self.drawer_line.is_none_or(|line| {
            let view = self.drawer_scroll.bounds();
            let scrolled = self.drawer_scroll.offset().y;
            self.drawer_scroll.bounds_for_item(line).is_none_or(|line| {
                line.bottom() + scrolled > view.top() && line.top() + scrolled < view.bottom()
            })
        });
        if following && let Some(line) = active {
            self.drawer_scroll
                .scroll_to_top_of_item(line.saturating_sub(CONTEXT));
        }
        self.drawer_line = active;
        true
    }

    pub(in crate::ui) fn persist_queue(&mut self) {
        self.send_library(LibraryCommand::Session(self.queue.state(self.position)));
        self.saved_at = Instant::now();
    }

    /// Save progress within the current track. Queue changes need `persist_queue`.
    pub(in crate::ui) fn persist_position(&mut self) {
        self.send_library(LibraryCommand::Position(self.position));
        self.saved_at = Instant::now();
    }

    pub(in crate::ui) fn save_preferences(&mut self) {
        self.preferences_changed = None;
        self.preferences.shuffle = self.queue.shuffle;
        self.preferences.repeat = self.queue.repeat;
        self.send_library(LibraryCommand::Preferences(self.preferences.clone()));
    }

    /// Save shortly, combining bursts such as a held volume key. Shutdown saves any remainder.
    pub(in crate::ui) fn save_preferences_soon(&mut self) {
        self.preferences_changed.get_or_insert_with(Instant::now);
    }

    pub(in crate::ui) fn load_current(&mut self) {
        self.load_current_at(0.);
    }

    pub(in crate::ui) fn sync_output_config(&mut self) {
        self.send_audio(AudioCommand::OutputConfig {
            device: self.preferences.output_device.clone(),
            #[cfg(any(windows, target_os = "linux"))]
            mode: self.preferences.output_mode,
            resampler: self.preferences.resampler_quality,
        });
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(in crate::ui) fn refresh_output_devices(&mut self) {
        self.output_devices = audio::output::list_output_devices();
    }

    pub(in crate::ui) fn load_current_at(&mut self, position: f64) {
        if self.metadata_busy() {
            return;
        }
        self.prepared_next = None;
        if let Some(song) = self.queue.current().cloned() {
            self.generation += 1;
            self.position = position.max(0.).min(song.duration.max(0.));
            self.duration = song.duration;
            self.is_playing = false;
            self.loading = true;
            self.loaded = false;
            self.ended = false;
            self.seeking = false;
            let (gain, replay_gain_db) = audio::replay_gain_info(
                &song.details,
                self.preferences.replay_gain,
                self.preferences.album_replay_gain,
            );
            let segment_start = song
                .details
                .cue_start_secs
                .and_then(|s| Duration::try_from_secs_f64(s.max(0.)).ok())
                .unwrap_or_default();
            let segment_end = song
                .details
                .cue_end_secs
                .and_then(|s| Duration::try_from_secs_f64(s.max(0.)).ok());
            self.send_audio(AudioCommand::Load {
                song_id: song.id,
                path: song.audio_path().to_path_buf(),
                generation: self.generation,
                start: Duration::try_from_secs_f64(self.position).unwrap_or_default(),
                gain,
                replay_gain_db,
                segment_start,
                segment_end,
            });
            self.cache_lyrics();
            self.persist_queue();
        }
    }

    pub(in crate::ui) fn sync_preload(&mut self) {
        if self.audio_edit_pending {
            return;
        }
        let next = (self.preferences.gapless
            && self.loaded
            && !self.ended
            && !self.metadata_busy()
            && self.sleep_timer.is_none())
        .then(|| self.queue.peek_next(true))
        .flatten()
        .map(|song| {
            let (gain, replay_gain_db) = audio::replay_gain_info(
                &song.details,
                self.preferences.replay_gain,
                self.preferences.album_replay_gain,
            );
            let segment_start = song
                .details
                .cue_start_secs
                .and_then(|s| Duration::try_from_secs_f64(s.max(0.)).ok())
                .unwrap_or_default();
            let segment_end = song
                .details
                .cue_end_secs
                .and_then(|s| Duration::try_from_secs_f64(s.max(0.)).ok());
            audio::NextTrack {
                song_id: song.id,
                path: song.audio_path().to_path_buf(),
                gain,
                replay_gain_db,
                segment_start,
                segment_end,
                token: 0,
            }
        });
        if next
            .as_ref()
            .map(|n| (&n.path, n.song_id, n.gain, n.segment_start, n.segment_end))
            == self
                .prepared_next
                .as_ref()
                .map(|n| (&n.path, n.song_id, n.gain, n.segment_start, n.segment_end))
        {
            return;
        }
        self.next_token += 1;
        self.prepared_next = next.map(|mut next| {
            next.token = self.next_token;
            next
        });
        self.send_audio(AudioCommand::PrepareNext {
            generation: self.generation,
            track: self.prepared_next.clone(),
        });
    }

    pub(in crate::ui) fn toggle(&mut self) {
        if self.metadata_busy() {
            return;
        }
        if self.loading {
            return;
        }
        if self.queue.current().is_none() {
            // Without anything to continue, play what the page shows, or else the whole library.
            let mut songs = self.page_songs();
            if songs.is_empty() {
                songs = self.songs_of(&Page::Library);
            }
            if !songs.is_empty() {
                self.queue.replace(songs, 0);
                self.load_current();
            }
        } else if self.ended || !self.loaded {
            self.load_current_at(if self.ended { 0. } else { self.position });
        } else if !self.loading {
            self.is_playing = !self.is_playing;
            self.send_audio(if self.is_playing {
                AudioCommand::Resume
            } else {
                AudioCommand::Pause
            });
            self.persist_position();
        }
    }

    pub(in crate::ui) fn next(&mut self) {
        if self.metadata_busy() {
            return;
        }
        if self.queue.at_end() {
            self.extend_queue();
        }
        if self.queue.next(false).is_some() {
            self.load_current();
        }
        self.queue_changed();
    }

    pub(in crate::ui) fn previous(&mut self) {
        if self.metadata_busy() {
            return;
        }
        if self.position > 3. && !self.ended {
            if self.loaded || self.loading {
                self.seek_to(0.);
            } else {
                self.position = 0.;
                self.persist_position();
            }
        } else if self.queue.previous().is_some() {
            self.load_current();
        }
        self.queue_changed();
    }

    pub(in crate::ui) fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        self.queue.set_shuffle(!self.queue.shuffle);
        self.persist_modes();
        self.queue_changed();
        cx.notify();
    }

    pub(in crate::ui) fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        self.queue.repeat = self.queue.repeat.cycle();
        self.sync_preload();
        self.persist_modes();
        cx.notify();
    }

    pub(in crate::ui) fn persist_modes(&mut self) {
        self.save_preferences();
        self.persist_queue();
    }

    pub(in crate::ui) fn stop(&mut self) {
        self.track_finished();
        self.prepared_next = None;
        self.generation += 1;
        self.send_audio(AudioCommand::Stop);
        self.is_playing = false;
        self.loading = false;
        self.loaded = false;
        self.position = 0.;
        self.duration = self.queue.current().map_or(0., |s| s.duration);
        self.ended = false;
        self.cache_lyrics();
        self.persist_queue();
    }

    pub(in crate::ui) fn seek_to(&mut self, seconds: f64) {
        if self.metadata_busy() {
            return;
        }
        if self.queue.current().is_none() {
            return;
        }
        let target = if seconds.is_finite() {
            seconds.clamp(0., self.duration.max(0.))
        } else {
            0.
        };
        if !self.loaded || self.ended {
            self.load_current_at(target);
        } else {
            self.position = target;
            self.send_audio(AudioCommand::Seek(
                Duration::try_from_secs_f64(target).unwrap_or_default(),
            ));
            self.persist_position();
        }
    }

    pub(in crate::ui) fn set_volume(
        &mut self,
        volume: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preferences.volume = volume.clamp(0., 1.);
        self.muted = false;
        self.send_audio(AudioCommand::Volume(self.preferences.volume));
        self.volume.update(cx, |slider, cx| {
            slider.set_value(self.preferences.volume * 100., window, cx)
        });
        self.save_preferences_soon();
        cx.notify();
    }

    pub(in crate::ui) fn mute(&mut self, cx: &mut Context<Self>) {
        self.muted = !self.muted;
        self.send_audio(AudioCommand::Volume(if self.muted {
            0.
        } else {
            self.preferences.volume
        }));
        cx.notify();
    }

    pub(in crate::ui) fn fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.immersive = !self.immersive;
        self.page_revision += 1;
        self.lyric_index = None;
        window.toggle_fullscreen();
        cx.notify();
    }
}
