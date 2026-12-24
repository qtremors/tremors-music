// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Worker composition, event handling, initialization, and shutdown.

use super::*;

const POLL_ACTIVE: Duration = Duration::from_millis(100);
const POLL_IDLE: Duration = Duration::from_millis(300);

impl MusicApp {
    pub(in crate::ui) fn new(
        paths: AppPaths,
        requests: Option<mpsc::Receiver<crate::launch::Request>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let view = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            view.update(cx, |this, cx| {
                if this.metadata_busy() {
                    this.status = "Finish saving your edits before closing.".into();
                    cx.notify();
                    false
                } else if this.closes_to_tray() {
                    crate::native::hide(window);
                    false
                } else if this.draft_dirty() {
                    this.open_overlay(Overlay::CloseUnsaved, window, cx);
                    false
                } else {
                    true
                }
            })
            .unwrap_or(true)
        });
        let (media, media_rx) = crate::media::open(window);
        let preferences = mixdio_core::library::saved_preferences(&paths.database);
        let library = service::spawn(paths.clone());
        let audio = audio::spawn();
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search library, or try format:flac rate>=96000…")
        });
        let folder_path = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Folder path, e.g. C:\\Music or /home/you/Music")
        });
        let relocate_path = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("New folder path, e.g. C:\\Music or /home/you/Music")
        });
        let playlist_name = cx.new(|cx| InputState::new(window, cx).placeholder("Playlist name"));
        let smart_name = cx.new(|cx| InputState::new(window, cx).placeholder("Smart mix name"));
        let smart_query = cx.new(|cx| {
            InputState::new(window, cx).placeholder("e.g. hires:true format:flac rate>=96000")
        });
        let seek = cx.new(|_| SliderState::new().min(0.).max(100.).step(0.1));
        let volume = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(70.)
        });
        let overlay_focus = cx.focus_handle();
        let lyrics_scroll = ListState::new(0, ListAlignment::Top, px(200.));
        let view = cx.entity().downgrade();
        lyrics_scroll.set_scroll_handler(move |_, _, cx| {
            let _ = view.update(cx, |this, cx| {
                this.lyric_follow = false;
                cx.notify();
            });
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let (folder_tx, folder_rx) = mpsc::channel();
        let (file_tx, file_rx) = mpsc::channel();
        let minimum_duration =
            cx.new(|cx| InputState::new(window, cx).placeholder("Minimum seconds"));
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter this page"));
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, state, event, _, cx| {
                if matches!(event, InputEvent::Change)
                    && !matches!(
                        this.page,
                        Page::Metadata(_) | Page::BatchMetadata(_) | Page::LyricsEditor(_)
                    )
                {
                    let query = state.read(cx).value().to_string();
                    if query == this.query {
                        return;
                    }
                    if !query.trim().is_empty() && this.page != Page::Search {
                        this.remember_scroll();
                        if this.history.len() >= 100 {
                            this.history.remove(0);
                        }
                        this.history.push(this.page.clone());
                        this.future.clear();
                        this.page = Page::Search;
                        this.restore_scroll();
                        this.page_revision += 1;
                    }
                    this.selection.clear();
                    this.query = query;
                    this.table_scroll = UniformListScrollHandle::new();
                    this.gallery_scroll = UniformListScrollHandle::new();
                    this.rebuild();
                    cx.notify();
                }
            }),
            cx.subscribe_in(&filter_input, window, |this, state, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let filter = state.read(cx).value().to_string();
                    if filter != this.filter {
                        this.filter = filter;
                        this.table_scroll = UniformListScrollHandle::new();
                        this.gallery_scroll = UniformListScrollHandle::new();
                        this.rebuild();
                    }
                    cx.notify();
                }
            }),
            // Enter goes from typing to the results.
            cx.subscribe_in(&filter_input, window, Self::enter_results),
            cx.subscribe_in(&search, window, Self::enter_results),
            cx.observe_window_bounds(window, |this, window, _| {
                if let Some(placement) = window_state::Placement::of(window.window_bounds()) {
                    this.placement = Some(placement);
                }
            }),
            cx.observe_window_visibility(window, |this, _, window, cx| {
                this.resting = !window.is_visible();
                if this.resting {
                    this.rest(window, cx);
                } else {
                    cx.notify();
                }
            }),
            cx.observe_window_appearance(window, |this, window, cx| {
                if this.preferences.follow_system {
                    this.apply_theme(window, cx);
                    cx.notify();
                }
            }),
            cx.subscribe_in(&playlist_name, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.save_playlist(window, cx);
                } else if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&smart_name, window, Self::smart_mix_input),
            cx.subscribe_in(&smart_query, window, Self::smart_mix_input),
            cx.subscribe_in(&relocate_path, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_relocate_folder(window, cx);
                } else if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&seek, window, |this, _, event, _, cx| {
                match event {
                    SliderEvent::Change(SliderValue::Single(v)) => {
                        this.seeking = true;
                        this.position = this.duration * (*v as f64 / 100.);
                    }
                    SliderEvent::Release(SliderValue::Single(v)) => {
                        let position = this.duration * (*v as f64 / 100.);
                        this.seek_to(position);
                        this.seeking = false;
                    }
                    _ => {}
                }
                cx.notify();
            }),
            cx.subscribe_in(&volume, window, |this, _, event, _, cx| {
                match event {
                    SliderEvent::Change(SliderValue::Single(v)) => {
                        this.muted = false;
                        this.preferences.volume = *v / 100.;
                        this.send_audio(AudioCommand::Volume(*v / 100.));
                    }
                    SliderEvent::Release(SliderValue::Single(v)) => {
                        this.preferences.volume = *v / 100.;
                        this.muted = false;
                        this.save_preferences();
                    }
                    _ => {}
                }
                cx.notify();
            }),
        ];
        cx.spawn_in(window, async move |this, cx| {
            let mut interval = POLL_ACTIVE;
            loop {
                cx.background_executor().timer(interval).await;
                // Always with the main window. `update_in` would pick the one the app was last
                // drawn in, which may be the mini player, and stop once that has closed.
                let Ok(Ok(next)) = cx.update(|window, cx| {
                    this.update(cx, |this, cx| {
                        this.poll(window, cx);
                        this.poll_interval(cx)
                    })
                }) else {
                    break;
                };
                interval = next;
            }
        })
        .detach();
        #[cfg(any(windows, target_os = "linux"))]
        let output_devices = audio::output::list_output_devices();
        let mut app = Self {
            panels: panels::Panels::new(cx),
            cells: panels::Cells::default(),
            backup_review: None,
            opening: opening::Opening::new(requests),
            main_window: window.window_handle(),
            mini: None,
            mini_placement: None,
            resting: false,
            #[cfg(windows)]
            tray: None,
            selection: Default::default(),
            metadata: None,
            batch_editor: None,
            lyric_editor: None,
            file_tx,
            file_rx,
            picking_file: false,
            minimum_duration,
            sleep_timer: None,
            timer_finish_track: false,
            timer_fade: true,
            timer_label: String::new(),
            timer_gain: 1.,
            page_revision: 0,
            paths,
            library,
            audio,
            signal_path: None,
            #[cfg(any(windows, target_os = "linux"))]
            output_devices,
            settings_tab: SettingsTab::AudioOutput,
            rg_progress: None,
            folder_rx,
            folder_tx,
            picking_folder: false,
            snapshot: Arc::new(Snapshot::default()),
            snapshot_revision: 0,
            initialized: false,
            preferences,
            loaded: false,
            page: Page::Home,
            rows: Vec::new(),
            row_summary: Default::default(),
            artist_collections: Vec::new(),
            show_artist_albums: true,
            gallery_columns: 4,
            page_scroll: ScrollHandle::new(),
            saved_scroll: Vec::new(),
            home_scroll: Default::default(),
            overlay_focus,
            overlay_return_focus: None,
            overlay_scroll: ScrollHandle::new(),
            table_scroll: UniformListScrollHandle::new(),
            gallery_scroll: UniformListScrollHandle::new(),
            query: String::new(),
            search,
            filter: String::new(),
            filter_input,
            filter_open: false,
            playlist_name,
            smart_name,
            smart_query,
            folder_path,
            relocate_path,
            seek,
            volume,
            focus,
            _subscriptions: subscriptions,
            queue: Queue::default(),
            generation: 0,
            prepared_next: None,
            audio_edit_pending: false,
            next_token: 0,
            sound: audio_settings::Controls::new(window, cx),
            is_playing: false,
            loading: false,
            ended: false,
            position: 0.,
            duration: 0.,
            seeking: false,
            scanning: false,
            status: "Loading your library…".into(),
            status_seen: (String::new(), Instant::now()),
            status_error: None,
            library_failed: false,
            warnings: Vec::new(),
            metadata_error: None,
            lyric_error: None,
            overlay: None,
            history: Vec::new(),
            future: Vec::new(),
            window_title: String::new(),
            placement: None,
            saved_at: Instant::now(),
            painted_position: 0.,
            preferences_changed: None,
            muted: false,
            immersive: false,
            right_drawer: None,
            drawer_scroll: ScrollHandle::new(),
            drawer_line: None,
            drawer_queue_scroll: UniformListScrollHandle::new(),
            drawer_position: None,
            tracker: Default::default(),
            listening_period: Default::default(),
            listening_report: None,
            checkup: None,
            undo: None,
            cover_palette_cache: std::collections::HashMap::new(),
            lyrics_scroll,
            lyric_plain_lines: Arc::new(Vec::new()),
            lyrics_source: None,
            lyric_follow: true,
            lyric_tools: false,
            lyric_index: None,
            lyric_lines: Arc::new(Vec::new()),
            media,
            media_rx,
            media_revision: None,
        };
        app.apply_theme(window, cx);
        app
    }

    fn enter_results(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, InputEvent::PressEnter { .. }) {
            self.selection.clear();
            self.move_cursor(1, 0, false, window, cx);
        }
    }

    pub(in crate::ui) fn send_library(&mut self, command: LibraryCommand) {
        if self.library.commands.send(command).is_err() {
            self.status = "Library worker stopped. Restart the app.".into();
            self.status_error = Some(self.status.clone());
        }
    }

    pub(in crate::ui) fn send_audio(&mut self, command: AudioCommand) {
        if self.audio.commands.send(command).is_err() {
            self.status = "Audio worker stopped. Restart the app.".into();
            self.status_error = Some(self.status.clone());
            self.is_playing = false;
        }
    }

    /// The next request from media keys, the desktop's player controls, or the tray.
    fn desktop_event(&self) -> Option<crate::media::Event> {
        #[cfg(windows)]
        if let Some(event) = self.tray.as_ref().and_then(crate::native::Tray::event) {
            return Some(event);
        }
        self.media_rx.try_recv().ok()
    }

    fn closes_to_tray(&self) -> bool {
        #[cfg(windows)]
        return self.tray.is_some();
        #[cfg(not(windows))]
        false
    }

    #[cfg(not(windows))]
    fn sync_tray(&mut self) {}

    /// Show the icon while it is wanted, with the playing track as its name.
    #[cfg(windows)]
    fn sync_tray(&mut self) {
        if !self.preferences.close_to_tray {
            self.tray = None;
            return;
        }
        if self.tray.is_none() {
            match crate::native::Tray::new() {
                Ok(tray) => self.tray = Some(tray),
                Err(error) => {
                    log::error!("Could not show an icon in the notification area: {error}");
                    self.status = "Could not show an icon in the notification area.".into();
                    self.preferences.close_to_tray = false;
                }
            }
        }
        if let Some(tray) = &self.tray {
            let track = self.queue.current().map(|song| {
                if song.artist.is_empty() {
                    song.title.clone()
                } else {
                    format!("{} — {}", song.title, song.artist)
                }
            });
            tray.set(track.as_deref(), self.is_playing);
        }
    }

    /// Poll less often while nothing plays or loads and another app is in use.
    fn poll_interval(&self, cx: &App) -> Duration {
        let busy = self.is_playing
            || self.loading
            || self.scanning
            || self.rg_progress.is_some()
            || self.sleep_timer.is_some()
            || self.opening.busy()
            || !self.initialized;
        if busy || cx.active_window().is_some() {
            POLL_ACTIVE
        } else {
            POLL_IDLE
        }
    }

    /// Clear finished notices after a while. Errors, warnings, and running work stay until they
    /// are dismissed or replaced.
    fn expire_status(&mut self) -> bool {
        if self.status_seen.0 != self.status {
            self.status_seen = (self.status.clone(), Instant::now());
            return false;
        }
        let keep = self.status.is_empty()
            || self.status.ends_with('…')
            || self.scanning
            || self.rg_progress.is_some()
            || !self.warnings.is_empty()
            || self.status_error.as_ref() == Some(&self.status);
        if keep || self.status_seen.1.elapsed() < Duration::from_secs(8) {
            return false;
        }
        self.status.clear();
        true
    }

    pub(in crate::ui) fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        while let Ok(event) = self.library.events.try_recv() {
            changed = true;
            match event {
                LibraryEvent::BackupLoaded(document) => self.review_backup(*document, window, cx),
                LibraryEvent::BackupRestored {
                    preferences,
                    warnings,
                } => {
                    self.status = "Library curation restored.".into();
                    self.warnings = warnings;
                    if let Some(preferences) = preferences {
                        self.preferences = *preferences;
                        self.initialize_sound(window, cx);
                        self.minimum_duration.update(cx, |input, cx| {
                            input.set_value(
                                self.preferences.minimum_duration.to_string(),
                                window,
                                cx,
                            )
                        });
                        self.queue.set_shuffle(self.preferences.shuffle);
                        self.queue.repeat = self.preferences.repeat;
                        self.apply_theme(window, cx);
                        self.set_volume(self.preferences.volume, window, cx);
                    }
                }
                LibraryEvent::Snapshot(snapshot) => {
                    if !self.initialized {
                        self.preferences = snapshot.preferences.clone();
                        self.initialize_sound(window, cx);
                        self.minimum_duration.update(cx, |input, cx| {
                            input.set_value(
                                self.preferences.minimum_duration.to_string(),
                                window,
                                cx,
                            )
                        });
                        self.queue.repeat = snapshot.preferences.repeat;
                        self.queue.shuffle = snapshot.preferences.shuffle;
                        self.position = self.queue.restore(&snapshot.session, &snapshot.songs);
                        self.duration = self.queue.current().map_or(0., |s| s.duration);
                        self.ended = self.duration > 0. && self.position >= self.duration;
                        self.cache_lyrics();
                        self.apply_theme(window, cx);
                        self.sync_output_config();
                        let volume = snapshot.preferences.volume.clamp(0., 1.);
                        self.send_audio(AudioCommand::Volume(volume));
                        self.volume
                            .update(cx, |slider, cx| slider.set_value(volume * 100., window, cx));
                        self.status = if snapshot.roots.is_empty() {
                            "Add a music folder to get started.".into()
                        } else {
                            "Your library is ready.".into()
                        };
                        self.initialized = true;
                    }
                    // Settings saves and unchanged rescans return the same music. Keep the view.
                    let previous = &self.snapshot.preferences;
                    let next = &snapshot.preferences;
                    if self.snapshot_revision > 0
                        && snapshot.same_library(&self.snapshot)
                        && previous.smart_playlists == next.smart_playlists
                    {
                        self.snapshot = snapshot;
                        continue;
                    }
                    let removed = self.queue.reconcile(&snapshot.songs);
                    if removed {
                        self.stop();
                    }
                    self.cache_lyrics();
                    self.snapshot = snapshot;
                    self.snapshot_revision = self.snapshot_revision.wrapping_add(1);
                    if let Page::Playlist(id) = self.page
                        && !self.snapshot.playlists.iter().any(|pl| pl.id == id)
                    {
                        self.page = Page::Library;
                        self.selection.clear();
                        self.filter.clear();
                        self.page_revision += 1;
                    }
                    self.rebuild();
                    self.refresh_report();
                }
                LibraryEvent::ListeningReport(report) => {
                    // A slower answer for a period that is no longer chosen is out of date.
                    if report.period == self.listening_period {
                        self.listening_report = Some(Arc::from(report));
                    }
                }
                LibraryEvent::CheckUp(findings) => self.checkup = Some(findings),
                LibraryEvent::ScanStarted => {
                    self.scanning = true;
                    self.warnings.clear();
                    self.status = "Scanning music folders…".into();
                }
                LibraryEvent::ScanProgress(p) => {
                    self.status = format!(
                        "Scanning: {} of {} · {} new · {}",
                        p.discovered,
                        p.total.max(p.discovered),
                        p.imported,
                        p.current
                    )
                }
                LibraryEvent::ScanFinished { message, warnings } => {
                    self.scanning = false;
                    self.status = message;
                    self.warnings = warnings;
                }
                LibraryEvent::ReplayGainProgress {
                    done,
                    total,
                    current,
                } => {
                    self.rg_progress = Some((done, total, current.clone()));
                    self.status = format!("ReplayGain EBU R128: {done}/{total} · {current}");
                }
                LibraryEvent::LyricsLoaded(document) => {
                    self.receive_lyrics(document, false, window, cx)
                }
                LibraryEvent::LyricsSaved(document) => {
                    self.receive_lyrics(document, true, window, cx)
                }
                LibraryEvent::LyricsError(id, message) => {
                    self.status = message.clone();
                    self.status_error = Some(message.clone());
                    if let Some(editor) = &mut self.lyric_editor
                        && editor.document.song_id == id
                    {
                        editor.saving = false;
                        editor.message = message;
                    } else if self.page == Page::LyricsEditor(id) {
                        self.lyric_error = Some(message);
                    }
                }
                LibraryEvent::MetadataLoaded(document) => {
                    self.receive_metadata(*document, false, window, cx)
                }
                LibraryEvent::MetadataSaved(document) => {
                    self.audio_edit_pending = false;
                    self.receive_metadata(*document, true, window, cx);
                    self.media_revision = None;
                }
                LibraryEvent::MetadataError(id, message) => {
                    self.audio_edit_pending = false;
                    self.status = message.clone();
                    self.status_error = Some(message.clone());
                    if self.page == Page::Metadata(id) {
                        if let Some(editor) = &mut self.metadata {
                            editor.saving = false;
                            editor.message = message;
                        } else {
                            self.metadata_error = Some(message);
                        }
                    }
                }
                LibraryEvent::PictureLoaded(id, picture) => {
                    self.append_picture(id, picture, window, cx)
                }
                LibraryEvent::OperationFinished { message, warnings } => {
                    self.rg_progress = None;
                    self.audio_edit_pending = false;
                    self.status = message;
                    self.warnings = warnings;
                }
                LibraryEvent::Warning(message) => {
                    self.warnings.push(message);
                }
                LibraryEvent::Error(message) => {
                    self.rg_progress = None;
                    self.audio_edit_pending = false;
                    self.library_failed = !self.initialized;
                    self.status = message.clone();
                    self.status_error = Some(message);
                    self.scanning = false;
                }
            }
        }
        while let Ok(event) = self.audio.events.try_recv() {
            match event {
                AudioEvent::SignalPath(sp) => {
                    self.signal_path = Some(sp);
                    changed = true;
                }
                AudioEvent::EditReady {
                    generation,
                    released,
                } => {
                    self.audio_edit_pending = false;
                    if released && generation == self.generation {
                        self.prepared_next = None;
                        self.loaded = false;
                        self.loading = false;
                        self.is_playing = false;
                        changed = true;
                    }
                }
                AudioEvent::Advanced {
                    generation,
                    track,
                    duration,
                } if generation == self.generation => {
                    if self
                        .sleep_timer
                        .as_ref()
                        .is_some_and(|t| t.stop_at_track_end(Instant::now()))
                    {
                        self.stop();
                        self.expire_timer();
                        self.queue_changed();
                        changed = true;
                    } else if self.prepared_next.as_ref().is_some_and(|next| {
                        next.token == track.token && next.song_id == track.song_id
                    }) && self
                        .queue
                        .peek_next(true)
                        .is_some_and(|next| next.id == track.song_id)
                        && self.queue.next(true).is_some()
                    {
                        self.prepared_next = None;
                        self.position = 0.;
                        self.duration = duration
                            .map(|d| d.as_secs_f64())
                            .unwrap_or_else(|| self.queue.current().map_or(0., |s| s.duration));
                        self.loading = false;
                        self.loaded = true;
                        self.ended = false;
                        self.cache_lyrics();
                        self.persist_queue();
                        self.track_started(track.song_id);
                        self.queue_changed();
                        changed = true;
                    } else {
                        // The previous track finished in the audio thread, but the queue or repeat
                        // mode changed before the boundary was polled; load the newly desired next
                        // track from 0:00 instead of reloading the finished track near EOF.
                        self.prepared_next = None;
                        if self.queue.next(true).is_some() {
                            self.load_current();
                        } else {
                            self.stop();
                        }
                        self.queue_changed();
                        changed = true;
                    }
                }
                AudioEvent::Loaded {
                    song_id,
                    generation,
                    duration,
                } if generation == self.generation => {
                    self.loading = false;
                    self.loaded = true;
                    self.is_playing = true;
                    self.ended = false;
                    if let Some(duration) = duration {
                        self.duration = duration.as_secs_f64();
                    }
                    self.track_started(song_id);
                    changed = true;
                }
                AudioEvent::Position {
                    generation,
                    position,
                    paused,
                } if generation == self.generation && !self.ended => {
                    let previous_playing = self.is_playing;
                    self.track_progressed(position.as_secs_f64());
                    if !self.seeking {
                        self.position = position.as_secs_f64();
                    }
                    self.is_playing = !paused;
                    changed |= self.is_playing != previous_playing;
                }
                AudioEvent::Finished { generation } if generation == self.generation => {
                    self.is_playing = false;
                    self.ended = true;
                    self.position = self.duration;
                    self.track_finished();
                    if self.queue.at_end() {
                        self.extend_queue();
                    }
                    if self
                        .sleep_timer
                        .as_ref()
                        .is_some_and(|t| t.stop_at_track_end(Instant::now()))
                    {
                        self.expire_timer();
                    } else if self.queue.next(true).is_some() {
                        self.load_current();
                    }
                    self.queue_changed();
                    changed = true;
                }
                AudioEvent::Error {
                    generation,
                    message,
                    fatal,
                } if generation == self.generation => {
                    self.status = message.clone();
                    self.status_error = Some(message);
                    if fatal {
                        self.loading = false;
                        self.loaded = false;
                        self.is_playing = false;
                    }
                    changed = true;
                }
                _ => {}
            }
        }
        covers::trim(window, cx);
        changed |= self.expire_status();
        self.sync_preload();
        changed |= self.poll_files();
        changed |= self.poll_timer();
        while let Ok(folder) = self.folder_rx.try_recv() {
            self.picking_folder = false;
            changed = true;
            if let Some(folder) = folder {
                self.send_library(LibraryCommand::AddFolderAndScan(folder));
                self.library.cancel.store(false, Ordering::Relaxed);
                self.scanning = true;
            }
        }
        changed |= self.receive_requests(window, cx);
        while let Some(event) = self.desktop_event() {
            use crate::media::Event;
            match event {
                Event::Toggle => self.toggle(),
                Event::Play if !self.is_playing => self.toggle(),
                Event::Pause if self.is_playing => self.toggle(),
                Event::Next => self.next(),
                Event::Previous => self.previous(),
                Event::Stop => self.stop(),
                Event::SeekBy(seconds) => self.seek_to(self.position + seconds),
                Event::SetPosition(position) => self.seek_to(position),
                Event::SetVolume(volume) if volume.is_finite() => {
                    self.set_volume(volume as f32, window, cx)
                }
                Event::SetShuffle(shuffle) => {
                    self.queue.set_shuffle(shuffle);
                    self.persist_modes();
                }
                Event::SetRepeat(repeat) => {
                    self.queue.repeat = repeat;
                    self.sync_preload();
                    self.persist_modes();
                }
                Event::Raise => self.bring_forward(window, cx),
                Event::Mini => {
                    if self.mini.is_none() {
                        self.enter_mini_player(window, cx);
                    }
                }
                Event::Quit => {
                    if self.metadata_busy() {
                        self.status = "Finish saving your edits before closing.".into();
                        self.bring_forward(window, cx);
                    } else if self.draft_dirty() {
                        self.open_overlay(Overlay::CloseUnsaved, window, cx);
                        self.bring_forward(window, cx);
                    } else {
                        self.leave_mini_player(window, cx);
                        window.remove_window();
                    }
                }
                _ => {}
            }
            self.queue_changed();
            changed = true;
        }
        self.sync_tray();
        let song = self.queue.current().map(Arc::as_ref);
        let revision = song.map(crate::media::revision);
        if let Some(media) = &mut self.media {
            if revision != self.media_revision {
                media.set_track(song.map(crate::media::Track::new));
                self.media_revision = revision;
            }
            media.set_playback(crate::media::Playback {
                playing: self.is_playing,
                position: self.position,
                speed: self.preferences.playback_speed as f64,
                volume: if self.muted {
                    0.
                } else {
                    self.preferences.volume as f64
                },
                shuffle: self.queue.shuffle,
                repeat: self.queue.repeat,
                can_go_next: self.preferences.autoplay || self.queue.peek_next(false).is_some(),
            });
        }
        if self.initialized && self.is_playing && self.saved_at.elapsed() >= Duration::from_secs(5)
        {
            self.persist_position();
        }
        if self
            .preferences_changed
            .is_some_and(|since| since.elapsed() >= Duration::from_millis(500))
        {
            self.save_preferences();
        }
        // Following the song redraws lyrics and the dock only, not the whole window.
        let mut lyrics_moved = self.follow_drawer_lyrics();
        if self.page == Page::Lyrics || self.immersive {
            let active = active_line(&self.lyric_lines, self.lyric_position());
            if active != self.lyric_index {
                self.lyric_index = active;
                lyrics_moved = true;
            }
            // Repaint while words light up one by one.
            lyrics_moved |= self.position != self.painted_position
                && self
                    .lyric_index
                    .and_then(|index| self.lyric_lines.get(index))
                    .is_some_and(|line| !line.words.is_empty());
        }
        // Positions arrive ten times a second, but most move the seek bar by less than a pixel.
        // Repaint for them only when the clock or bar looks different.
        let mut moved = lyrics_moved || self.position as u64 != self.painted_position as u64;
        if !self.seeking {
            let percent = if self.duration > 0. {
                ((self.position / self.duration) * 100.).clamp(0., 100.) as f32
            } else {
                0.
            };
            let shown = match self.seek.read(cx).value() {
                SliderValue::Single(v) => v,
                SliderValue::Range(v, _) => v,
            };
            if changed || moved || (shown - percent).abs() > 0.2 {
                self.seek
                    .update(cx, |slider, cx| slider.set_value(percent, window, cx));
                moved = true;
            }
        }
        if changed || moved {
            self.painted_position = self.position;
        }
        if changed {
            cx.notify();
        } else if moved {
            self.position_moved(lyrics_moved, cx);
        }
    }
}

impl Drop for MusicApp {
    fn drop(&mut self) {
        if let Some(placement) = &self.placement
            && let Err(error) = placement.save(&self.paths.data)
        {
            log::warn!("Could not remember the window: {error}");
        }
        if !self.initialized {
            return;
        }
        self.library.cancel.store(true, Ordering::Relaxed);
        self.track_finished();
        let session = self.queue.state(self.position);
        let preferences = self.preferences.clone();
        let (ack_tx, ack_rx) = mpsc::channel();
        let sent = self
            .library
            .commands
            .send(LibraryCommand::Shutdown {
                session: session.clone(),
                preferences: preferences.clone(),
                ack: ack_tx,
            })
            .is_ok();
        if sent {
            match ack_rx.recv_timeout(Duration::from_secs(2)) {
                Ok(Ok(())) => return,
                Ok(Err(error)) => {
                    log::error!("Could not save playback state at shutdown: {error}");
                    return;
                }
                Err(_) => {}
            }
        }
        // Fallback if the worker already stopped or timed out.
        let result = mixdio_core::library::Library::open(&self.paths.database)
            .and_then(|mut library| library.save_shutdown_state(&session, &preferences));
        if let Err(error) = result {
            log::error!("Could not save playback state at shutdown: {error:#}");
        }
    }
}
