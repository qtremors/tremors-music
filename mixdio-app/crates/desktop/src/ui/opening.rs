// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Play files opened from the desktop or dropped on the window, in the library or not.

use super::*;
use crate::launch::{Action, Request};
use mixdio_core::{open::Opened, text::natural_key};

/// Desktops open several chosen files one by one. Requests this close together belong together.
const SETTLE: Duration = Duration::from_millis(250);

pub(super) struct Opening {
    requests: Option<mpsc::Receiver<Request>>,
    waiting: Vec<Request>,
    last_arrival: Instant,
    /// Files being read, and whether they join the queue instead of replacing it.
    reading: Option<(bool, mpsc::Receiver<Opened>)>,
}

impl Opening {
    pub fn new(requests: Option<mpsc::Receiver<Request>>) -> Self {
        Self {
            requests,
            waiting: Vec::new(),
            last_arrival: Instant::now(),
            reading: None,
        }
    }

    pub fn busy(&self) -> bool {
        self.reading.is_some() || !self.waiting.is_empty()
    }
}

/// Combine requests that arrived together. Files chosen in a file manager arrive in any order, so
/// they are sorted like the file manager shows them.
fn combine(requests: Vec<Request>) -> (bool, Vec<PathBuf>) {
    let enqueue = requests
        .iter()
        .all(|request| request.action == Action::Enqueue);
    let several = requests.len() > 1;
    let mut paths: Vec<_> = requests
        .into_iter()
        .flat_map(|request| request.paths)
        .collect();
    if several {
        paths.sort_by_cached_key(|path| natural_key(&path.to_string_lossy()));
        paths.dedup();
    }
    (enqueue, paths)
}

fn outcome(opened: &Opened, enqueue: bool) -> String {
    let name = |path: &PathBuf| {
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned()
    };
    match (&opened.songs[..], &opened.failed[..]) {
        ([], []) => "There is nothing to play here.".into(),
        ([], [one]) => format!("Could not play {}.", name(one)),
        ([], failed) => format!("Could not play {}.", count_label(failed.len(), "file")),
        (songs, []) if !enqueue && songs.len() > 1 => {
            format!("Playing {}.", count_label(songs.len(), "track"))
        }
        (_, []) => String::new(),
        (_, [one]) => format!("Skipped {}, which could not be read.", name(one)),
        (_, failed) => format!(
            "Skipped {} that could not be read.",
            count_label(failed.len(), "file")
        ),
    }
}

impl MusicApp {
    /// Carry out what other copies of the app were asked to do. Returns whether anything changed.
    pub(in crate::ui) fn receive_requests(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut changed = false;
        while let Some(request) = self
            .opening
            .requests
            .as_ref()
            .and_then(|requests| requests.try_recv().ok())
        {
            changed = true;
            match request.action {
                Action::Toggle => self.toggle(),
                Action::Next => self.next(),
                Action::Previous => self.previous(),
                Action::Stop => self.stop(),
                Action::Open => {
                    self.bring_forward(window, cx);
                    self.open_paths(request);
                }
                Action::Enqueue => self.open_paths(request),
            }
            self.queue_changed();
        }
        if self.opening.reading.is_none()
            && self.initialized
            && !self.metadata_busy()
            && !self.opening.waiting.is_empty()
            && self.opening.last_arrival.elapsed() >= SETTLE
        {
            self.read_waiting(cx);
            changed = true;
        }
        if let Some((enqueue, opened)) = &self.opening.reading {
            let enqueue = *enqueue;
            match opened.try_recv() {
                Ok(opened) => {
                    self.opening.reading = None;
                    self.play_opened(opened, enqueue);
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.opening.reading = None;
                    self.status = "Could not read these files.".into();
                    changed = true;
                }
            }
        }
        changed
    }

    fn open_paths(&mut self, request: Request) {
        if !request.paths.is_empty() {
            self.opening.waiting.push(request);
            self.opening.last_arrival = Instant::now();
        }
    }

    fn read_waiting(&mut self, cx: &mut Context<Self>) {
        let (enqueue, paths) = combine(std::mem::take(&mut self.opening.waiting));
        let snapshot = Arc::clone(&self.snapshot);
        let covers = self.paths.covers.clone();
        let (tx, rx) = mpsc::channel();
        cx.background_executor()
            .spawn(async move {
                let _ = tx.send(mixdio_core::open::open(&paths, &snapshot, &covers));
            })
            .detach();
        self.opening.reading = Some((enqueue, rx));
        self.status = "Opening…".into();
    }

    fn play_opened(&mut self, opened: Opened, enqueue: bool) {
        let status = outcome(&opened, enqueue);
        if !opened.songs.is_empty() {
            if enqueue {
                self.enqueue(None, opened.songs);
            } else {
                self.queue.replace(opened.songs, 0);
                self.load_current();
                self.queue_changed();
                self.status.clear();
            }
        }
        if !status.is_empty() {
            self.status = status;
        }
    }

    /// Folders and playlists dropped on the window join the library. Files play right away.
    pub(in crate::ui) fn drop_files(&mut self, paths: &[PathBuf]) {
        let mut folders = false;
        let mut files = Vec::new();
        for path in paths {
            let playlist = path.extension().is_some_and(|extension| {
                ["m3u", "m3u8"]
                    .iter()
                    .any(|known| extension.eq_ignore_ascii_case(known))
            });
            if path.is_dir() {
                folders = true;
                self.send_library(LibraryCommand::AddFolder(path.clone()));
            } else if playlist {
                self.send_library(LibraryCommand::ImportPlaylist(path.clone()));
            } else {
                files.push(path.clone());
            }
        }
        if folders {
            self.start_scan();
        }
        self.open_paths(Request {
            action: Action::Open,
            paths: files,
        });
    }

    /// Show the window, wherever it is.
    pub(in crate::ui) fn bring_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_mini_player(window, cx);
        crate::native::show(window);
        cx.activate(true);
    }

    /// The library ids of tracks to keep, edit, or collect. Tracks opened from outside the library
    /// have none, so they are left out and the notice says why.
    pub(in crate::ui) fn library_ids(&mut self, songs: &[Arc<Song>]) -> Option<Vec<i64>> {
        let ids: Vec<_> = songs
            .iter()
            .filter(|song| !song.is_outside())
            .map(|song| song.id)
            .collect();
        if ids.is_empty() && !songs.is_empty() {
            self.status = "Add this music to your library first.".into();
            return None;
        }
        Some(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // The interface toolkit exports a `test` attribute of its own.
    use core::prelude::v1::test;

    fn request(action: Action, paths: &[&str]) -> Request {
        Request {
            action,
            paths: paths.iter().map(PathBuf::from).collect(),
        }
    }

    #[test]
    fn files_opened_together_play_in_order() {
        let (enqueue, paths) = combine(vec![
            request(Action::Open, &["/m/10 Ten.flac"]),
            request(Action::Open, &["/m/2 Two.flac"]),
            request(Action::Enqueue, &["/m/2 Two.flac"]),
        ]);
        assert!(!enqueue);
        assert_eq!(
            paths,
            [
                PathBuf::from("/m/2 Two.flac"),
                PathBuf::from("/m/10 Ten.flac")
            ]
        );
        // One request keeps the order it was given in.
        let (enqueue, paths) = combine(vec![request(Action::Enqueue, &["/m/b", "/m/a", "/m/b"])]);
        assert!(enqueue);
        assert_eq!(paths.len(), 3);
        assert_eq!(paths[0], PathBuf::from("/m/b"));
    }

    #[test]
    fn the_installer_offers_every_kind_of_music() {
        let recipe = concat!(env!("CARGO_MANIFEST_DIR"), "/../../installer/windows.nsi");
        let recipe = std::fs::read_to_string(recipe).unwrap();
        let mut offered: Vec<_> = recipe
            .lines()
            .filter_map(|line| line.trim().strip_prefix("!insertmacro ${ACTION} \""))
            .filter_map(|line| line.split('"').next())
            .collect();
        offered.sort_unstable();
        let mut known: Vec<_> = mixdio_core::scanner::EXTENSIONS
            .iter()
            .copied()
            .filter(|extension| !["mp4", "webm"].contains(extension))
            .chain(["m3u", "m3u8"])
            .collect();
        known.sort_unstable();
        assert_eq!(offered, known);
    }

    #[test]
    fn opening_says_what_happened() {
        let opened = |count, failed: &[&str]| Opened {
            songs: (0..count).map(|_| Arc::new(Song::default())).collect(),
            failed: failed.iter().map(PathBuf::from).collect(),
        };
        assert_eq!(outcome(&opened(1, &[]), false), "");
        assert_eq!(outcome(&opened(2, &[]), false), "Playing 2 tracks.");
        assert_eq!(
            outcome(&opened(0, &["/m/notes.txt"]), false),
            "Could not play notes.txt."
        );
        assert_eq!(
            outcome(&opened(1, &["/m/a.txt", "/m/b.txt"]), true),
            "Skipped 2 files that could not be read."
        );
    }
}
