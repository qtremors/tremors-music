// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

mod operations;

use crate::{
    library::Library,
    model::{Snapshot, count_label, warning_suffix},
    queue::QueueState,
    scanner::{self, ScanProgress},
    settings::{AppPaths, Preferences, path_starts_with},
    snapshot::{self, Change},
};
use anyhow::Result;
use notify::{RecursiveMode, Watcher};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

#[derive(Debug)]
pub enum LibraryCommand {
    Refresh,
    Shutdown {
        session: QueueState,
        preferences: Preferences,
        ack: Sender<Result<(), String>>,
    },
    Backup(PathBuf),
    ReadBackup(PathBuf),
    RestoreBackup(Box<crate::backup::Restore>),
    ReadMetadata(i64),
    ReadLyrics(i64),
    SaveLyrics(crate::lyrics::file::Document),
    SaveMetadata(Box<crate::metadata::MetadataDocument>, Option<Receiver<()>>),
    ApplyBatchMetadata(
        Vec<i64>,
        crate::metadata::BatchMetadataPatch,
        Option<Receiver<()>>,
    ),
    ScanReplayGain {
        song_ids: Vec<i64>,
        album_mode: bool,
    },
    LoadPicture(i64, PathBuf),
    SetArtwork(String, Option<PathBuf>),
    ImportPlaylist(PathBuf),
    ExportPlaylist(i64, PathBuf, bool),
    Session(QueueState),
    /// Remember the playback position without rewriting the queue.
    Position(f64),
    ReplaceFolder(PathBuf, PathBuf),
    Reset(bool),
    CleanArtwork,
    AddFolder(PathBuf),
    AddFolderAndScan(PathBuf),
    RelocateAndScan(PathBuf, PathBuf),
    RemoveFolder(PathBuf),
    Scan,
    Favorite(i64),
    SetFavorites(Vec<i64>, bool),
    AddManyToPlaylist(i64, Vec<i64>),
    Played(i64),
    /// Remember a finished listen.
    Listened(crate::listening::Listen),
    ListeningReport(crate::listening::Period),
    ClearListening,
    CheckUp,
    Preferences(Preferences),
    CreatePlaylist(String),
    CreatePlaylistWith {
        name: String,
        songs: Vec<i64>,
        cover: Option<PathBuf>,
    },
    /// Put a track back at an index within a playlist.
    InsertEntry {
        playlist: i64,
        song: i64,
        index: usize,
    },
    RenamePlaylist(i64, String),
    DeletePlaylist(i64),
    AddToPlaylist(i64, i64),
    RemoveEntry(i64),
    MoveEntry(i64, i64, isize),
}

pub enum LibraryEvent {
    Snapshot(Arc<Snapshot>),
    BackupLoaded(Box<crate::backup::Backup>),
    BackupRestored {
        preferences: Option<Box<Preferences>>,
        warnings: Vec<String>,
    },
    ScanStarted,
    ScanProgress(ScanProgress),
    ScanFinished {
        message: String,
        warnings: Vec<String>,
    },
    ReplayGainProgress {
        done: usize,
        total: usize,
        current: String,
    },
    ListeningReport(Box<crate::listening::Report>),
    CheckUp(Vec<crate::checkup::Finding>),
    LyricsLoaded(crate::lyrics::file::Document),
    LyricsSaved(crate::lyrics::file::Document),
    LyricsError(i64, String),
    MetadataLoaded(Box<crate::metadata::MetadataDocument>),
    MetadataSaved(Box<crate::metadata::MetadataDocument>),
    MetadataError(i64, String),
    PictureLoaded(i64, crate::metadata::Artwork),
    OperationFinished {
        message: String,
        warnings: Vec<String>,
    },
    Error(String),
    Warning(String),
}

pub struct LibraryHandle {
    pub commands: Sender<LibraryCommand>,
    pub events: Receiver<LibraryEvent>,
    pub cancel: Arc<AtomicBool>,
}

pub fn spawn(paths: AppPaths) -> LibraryHandle {
    let (commands, rx) = mpsc::channel();
    let (tx, events) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = cancel.clone();
    std::thread::Builder::new()
        .name("mixdio-library".into())
        .spawn(move || {
            if let Err(e) = worker(paths, rx, &tx, &worker_cancel) {
                let _ = tx.send(LibraryEvent::Error(format!("Library error: {e:#}")));
            }
        })
        .expect("Could not start library worker");
    LibraryHandle {
        commands,
        events,
        cancel,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct DirIdentity {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(not(unix))]
    created_ns: u64,
}

fn dir_identity(path: &Path) -> Option<DirIdentity> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_dir() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(DirIdentity {
            dev: meta.dev(),
            ino: meta.ino(),
        })
    }
    #[cfg(not(unix))]
    {
        let created_ns = meta
            .created()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos().min(u64::MAX as u128) as u64);
        Some(DirIdentity { created_ns })
    }
}

fn is_relevant_watch_path(path: &Path, excluded: &[PathBuf]) -> bool {
    if excluded.iter().any(|folder| path_starts_with(path, folder)) {
        return false;
    }
    if let Some(name) = path.file_name().and_then(|n| n.to_str())
        && (name.starts_with(".tmp") || name.ends_with(".tmp"))
    {
        return false;
    }
    if path.is_dir() || !path.exists() {
        // Directory changes or deletions may affect audio/lyrics/cover files inside.
        return true;
    }
    if scanner::supported(path) {
        return true;
    }
    if path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        e.eq_ignore_ascii_case("lrc")
            || e.eq_ignore_ascii_case("ttml")
            || e.eq_ignore_ascii_case("txt")
            || e.eq_ignore_ascii_case("jpg")
            || e.eq_ignore_ascii_case("jpeg")
            || e.eq_ignore_ascii_case("png")
    }) {
        return true;
    }
    false
}

fn send_snapshot(
    library: &Library,
    current: &mut Arc<Snapshot>,
    change: &Change,
    tx: &Sender<LibraryEvent>,
) -> Result<()> {
    match snapshot::refresh(library, current, change) {
        Ok(snapshot) => {
            *current = Arc::new(snapshot);
            tx.send(LibraryEvent::Snapshot(Arc::clone(current)))?;
        }
        Err(e) => {
            tx.send(LibraryEvent::Error(format!(
                "Could not refresh library snapshot: {e:#}"
            )))?;
        }
    }
    Ok(())
}

struct WatchBackoff {
    next_attempt: Instant,
    delay: Duration,
    warned: bool,
}

fn worker(
    paths: AppPaths,
    rx: Receiver<LibraryCommand>,
    tx: &Sender<LibraryEvent>,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut library = Library::open(&paths.database)?;
    let mut current = Arc::new(snapshot::load(&library)?);
    tx.send(LibraryEvent::Snapshot(Arc::clone(&current)))?;
    let epoch = Instant::now();
    let elapsed_ms = move || epoch.elapsed().as_millis().min(u64::MAX as u128) as u64;

    let dirty = Arc::new(AtomicU64::new(0));
    let suppress_until = Arc::new(AtomicU64::new(0));
    let excluded_shared: Arc<Mutex<Vec<PathBuf>>> = Arc::new(Mutex::new(Vec::new()));

    let changed = dirty.clone();
    let suppress = suppress_until.clone();
    let excluded_for_watch = excluded_shared.clone();
    let watch_errors = tx.clone();
    let mut watcher =
        match notify::recommended_watcher(move |event: notify::Result<notify::Event>| match event {
            Ok(event) if !matches!(event.kind, notify::EventKind::Access(_)) => {
                let now_ms = epoch.elapsed().as_millis().min(u64::MAX as u128) as u64;
                if now_ms < suppress.load(Ordering::Relaxed) {
                    return;
                }
                let relevant = if event.paths.is_empty() {
                    true
                } else {
                    let excluded = excluded_for_watch
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    event
                        .paths
                        .iter()
                        .any(|p| is_relevant_watch_path(p, &excluded))
                };
                if relevant {
                    changed.store(now_ms.max(1), Ordering::Relaxed);
                }
            }
            Err(e) => {
                let _ = watch_errors.send(LibraryEvent::Warning(format!("Folder watcher: {e}")));
            }
            _ => {}
        }) {
            Ok(w) => Some(w),
            Err(e) => {
                let _ = tx.send(LibraryEvent::Warning(format!(
                    "Folder watching unavailable: {e}"
                )));
                None
            }
        };

    let mut watched: HashMap<PathBuf, DirIdentity> = HashMap::new();
    let mut retry_backoff: HashMap<PathBuf, WatchBackoff> = HashMap::new();
    let mut stale_reappear: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let mut config_dirty = true;
    let mut cached_roots: Vec<PathBuf> = Vec::new();
    let mut cached_watch_enabled = true;
    let mut last_scan: u64 = 0;

    loop {
        if config_dirty {
            match library.watch_config() {
                Ok((roots, watch_enabled, excluded)) => {
                    cached_roots = roots;
                    cached_watch_enabled = watch_enabled;
                    if let Ok(mut guard) = excluded_shared.lock() {
                        *guard = excluded;
                    }
                    retry_backoff.retain(|root, _| cached_roots.contains(root));
                    stale_reappear.retain(|root| cached_roots.contains(root));
                    config_dirty = false;
                }
                Err(e) => {
                    tx.send(LibraryEvent::Warning(format!(
                        "Could not read folder watch settings: {e:#}"
                    )))?;
                }
            }
        }
        if let Some(watcher) = &mut watcher {
            let wanted: Vec<PathBuf> = if cached_watch_enabled {
                cached_roots.clone()
            } else {
                Vec::new()
            };
            // Drop stale registrations when a root is removed, disappears, or is recreated
            // with a different directory identity (CORE-002).
            let stale: Vec<(PathBuf, bool)> = watched
                .iter()
                .filter_map(|(root, saved_id)| {
                    if !wanted.contains(root) {
                        return Some((root.clone(), false));
                    }
                    match dir_identity(root) {
                        Some(current_id) if current_id == *saved_id => None,
                        _ => Some((root.clone(), true)),
                    }
                })
                .collect();
            for (root, still_wanted) in stale {
                let _ = watcher.unwatch(&root);
                watched.remove(&root);
                if still_wanted {
                    stale_reappear.insert(root);
                }
            }
            let now = Instant::now();
            for root in wanted {
                if watched.contains_key(&root) {
                    continue;
                }
                if retry_backoff
                    .get(&root)
                    .is_some_and(|entry| now < entry.next_attempt)
                {
                    continue;
                }
                if let Some(id) = dir_identity(&root) {
                    match watcher.watch(&root, RecursiveMode::Recursive) {
                        Ok(()) => {
                            watched.insert(root.clone(), id);
                            let recovered = retry_backoff.remove(&root).is_some()
                                || stale_reappear.remove(&root);
                            // Trigger a debounced scan only when a previously missing/recreated root returns.
                            if recovered && last_scan > 0 {
                                dirty.store(elapsed_ms().max(1), Ordering::Relaxed);
                            }
                        }
                        Err(e) => {
                            let entry = retry_backoff.entry(root.clone()).or_insert(WatchBackoff {
                                next_attempt: now,
                                delay: Duration::from_secs(2),
                                warned: false,
                            });
                            if !entry.warned {
                                let _ = tx.send(LibraryEvent::Warning(format!(
                                    "Could not watch {}: {e}",
                                    root.display()
                                )));
                                entry.warned = true;
                            }
                            entry.next_attempt = now + entry.delay;
                            entry.delay = (entry.delay * 2).min(Duration::from_secs(60));
                        }
                    }
                } else {
                    let entry = retry_backoff.entry(root).or_insert(WatchBackoff {
                        next_attempt: now,
                        delay: Duration::from_secs(2),
                        warned: false,
                    });
                    entry.next_attempt = now + entry.delay;
                    entry.delay = (entry.delay * 2).min(Duration::from_secs(60));
                }
            }
        }
        let mut command = match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(command) => command,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let change = dirty.load(Ordering::Relaxed);
                let now_ms = elapsed_ms();
                if cached_watch_enabled
                    && change > 0
                    && now_ms.saturating_sub(change) >= 1500
                    && (last_scan == 0 || now_ms.saturating_sub(last_scan) >= 5000)
                    && !cached_roots.is_empty()
                {
                    dirty.store(0, Ordering::Relaxed);
                    cancel.store(false, Ordering::Relaxed);
                    LibraryCommand::Scan
                } else {
                    continue;
                }
            }
        };
        if let LibraryCommand::Shutdown {
            session,
            preferences,
            ack,
        } = command
        {
            let outcome = library
                .save_shutdown_state(&session, &preferences)
                .map_err(|e| format!("{e:#}"));
            let _ = ack.send(outcome);
            break;
        }
        let folder_change = match &command {
            LibraryCommand::AddFolderAndScan(path) => Some(library.add_root(path)),
            LibraryCommand::RelocateAndScan(old, new) => Some(library.replace_root(old, new)),
            _ => None,
        };
        if let Some(result) = folder_change {
            if let Err(e) = result {
                tx.send(LibraryEvent::Error(format!("{e:#}")))?;
                continue;
            }
            config_dirty = true;
            send_snapshot(&library, &mut current, &Change::Everything, tx)?;
            command = LibraryCommand::Scan;
        }
        let saved_state = match &command {
            LibraryCommand::Session(state) => Some(library.save_session(state)),
            LibraryCommand::Position(position) => Some(library.save_position(*position)),
            LibraryCommand::Listened(listen) => Some(library.add_listen(listen)),
            _ => None,
        };
        if let Some(result) = saved_state {
            if let Err(e) = result {
                tx.send(LibraryEvent::Error(format!(
                    "Cannot save playback state: {e:#}"
                )))?;
            }
            continue;
        }
        // Reports read the library without changing it, so no snapshot follows.
        let report = match &command {
            LibraryCommand::ListeningReport(period) => Some(
                library
                    .listening_report(*period, crate::model::now())
                    .map(|report| LibraryEvent::ListeningReport(Box::new(report))),
            ),
            LibraryCommand::CheckUp => Some(Ok(LibraryEvent::CheckUp(crate::checkup::summary(
                &current.songs,
            )))),
            _ => None,
        };
        if let Some(report) = report {
            tx.send(report.unwrap_or_else(|e| LibraryEvent::Error(format!("{e:#}"))))?;
            continue;
        }
        if let Some(result) = operations::execute(&command, &mut library, &paths) {
            match result {
                Ok(outcome) => {
                    if outcome.modified_music_files {
                        suppress_until.store(elapsed_ms().saturating_add(1500), Ordering::Relaxed);
                        dirty.store(0, Ordering::Relaxed);
                    }
                    if matches!(command, LibraryCommand::RestoreBackup(_)) {
                        config_dirty = true;
                    }
                    tx.send(outcome.event)?;
                    if outcome.mutates_library {
                        send_snapshot(&library, &mut current, &Change::Everything, tx)?;
                    }
                }
                Err(error) => {
                    let message = format!("{error:#}");
                    tx.send(match &command {
                        LibraryCommand::ReadLyrics(id) => LibraryEvent::LyricsError(*id, message),
                        LibraryCommand::SaveLyrics(doc) => {
                            LibraryEvent::LyricsError(doc.song_id, message)
                        }
                        LibraryCommand::ReadMetadata(id) => {
                            LibraryEvent::MetadataError(*id, message)
                        }
                        LibraryCommand::SaveMetadata(doc, _) => {
                            LibraryEvent::MetadataError(doc.song_id, message)
                        }
                        _ => LibraryEvent::Error(message),
                    })?;
                }
            }
            continue;
        }
        let touches_config = matches!(
            command,
            LibraryCommand::AddFolder(_)
                | LibraryCommand::RemoveFolder(_)
                | LibraryCommand::ReplaceFolder(_, _)
                | LibraryCommand::Preferences(_)
                | LibraryCommand::Reset(_)
        );
        let change = match &command {
            LibraryCommand::Played(id) | LibraryCommand::Favorite(id) => Change::Songs(vec![*id]),
            LibraryCommand::SetFavorites(ids, _) => Change::Songs(ids.clone()),
            LibraryCommand::Preferences(_) => Change::Preferences,
            LibraryCommand::CreatePlaylist(_)
            | LibraryCommand::CreatePlaylistWith { .. }
            | LibraryCommand::InsertEntry { .. }
            | LibraryCommand::RenamePlaylist(..)
            | LibraryCommand::DeletePlaylist(_)
            | LibraryCommand::AddToPlaylist(..)
            | LibraryCommand::AddManyToPlaylist(..)
            | LibraryCommand::RemoveEntry(_)
            | LibraryCommand::MoveEntry(..) => Change::Curation,
            _ => Change::Everything,
        };
        let result = (|| -> Result<()> {
            match command {
                LibraryCommand::Shutdown { .. }
                | LibraryCommand::Backup(_)
                | LibraryCommand::ReadBackup(_)
                | LibraryCommand::RestoreBackup(_)
                | LibraryCommand::ReadLyrics(_)
                | LibraryCommand::SaveLyrics(_)
                | LibraryCommand::ReadMetadata(_)
                | LibraryCommand::SaveMetadata(..)
                | LibraryCommand::ApplyBatchMetadata(..)
                | LibraryCommand::LoadPicture(..)
                | LibraryCommand::SetArtwork(..)
                | LibraryCommand::ImportPlaylist(_)
                | LibraryCommand::ExportPlaylist(..) => unreachable!(),
                LibraryCommand::ScanReplayGain {
                    song_ids,
                    album_mode,
                } => {
                    let snapshot = library.full_snapshot()?;
                    let targets: Vec<Arc<crate::model::Song>> = if song_ids.is_empty() {
                        snapshot
                            .songs
                            .into_iter()
                            .filter(|s| !s.is_cue_track())
                            .collect()
                    } else {
                        let wanted: std::collections::HashSet<i64> = song_ids.into_iter().collect();
                        snapshot
                            .songs
                            .into_iter()
                            .filter(|s| wanted.contains(&s.id) && !s.is_cue_track())
                            .collect()
                    };
                    let total = targets.len();
                    let mut groups: std::collections::BTreeMap<(String, String), Vec<PathBuf>> =
                        std::collections::BTreeMap::new();
                    if album_mode {
                        for s in &targets {
                            groups
                                .entry((s.album.clone(), s.album_artist.clone()))
                                .or_default()
                                .push(s.path.clone());
                        }
                    } else {
                        for (i, s) in targets.iter().enumerate() {
                            groups.insert((format!("{i}"), s.title.clone()), vec![s.path.clone()]);
                        }
                    }
                    let mut done = 0usize;
                    let mut updated = 0usize;
                    let mut warnings = Vec::new();
                    for (_, group_paths) in groups {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let current_label = group_paths
                            .first()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let _ = tx.send(LibraryEvent::ReplayGainProgress {
                            done,
                            total,
                            current: current_label,
                        });
                        match crate::playback::replaygain::scan_group(&group_paths, cancel) {
                            Ok(results) => {
                                for r in results {
                                    done += 1;
                                    match crate::playback::replaygain::write_replaygain_tags(&r) {
                                        Ok(()) => {
                                            if let Ok(song) =
                                                scanner::read_song(&r.path, &paths.covers)
                                                && let Some(parent) =
                                                    song.path.parent().map(Path::to_path_buf)
                                            {
                                                let _ = library.apply_scan(
                                                    &parent,
                                                    &[song],
                                                    &Default::default(),
                                                    false,
                                                );
                                            }
                                            updated += 1;
                                        }
                                        Err(e) => {
                                            if warnings.len() < 20 {
                                                warnings
                                                    .push(format!("{}: {e:#}", r.path.display()));
                                            }
                                        }
                                    }
                                    let _ = tx.send(LibraryEvent::ReplayGainProgress {
                                        done,
                                        total,
                                        current: r
                                            .path
                                            .file_name()
                                            .unwrap_or_default()
                                            .to_string_lossy()
                                            .into_owned(),
                                    });
                                }
                            }
                            Err(e) => {
                                done += group_paths.len();
                                if warnings.len() < 20 {
                                    warnings.push(format!("{e:#}"));
                                }
                            }
                        }
                    }
                    suppress_until.store(elapsed_ms().saturating_add(1500), Ordering::Relaxed);
                    dirty.store(0, Ordering::Relaxed);
                    tx.send(LibraryEvent::OperationFinished {
                        message: format!(
                            "ReplayGain scanned: {} updated{}.",
                            count_label(updated, "track"),
                            warning_suffix(warnings.len())
                        ),
                        warnings,
                    })?;
                }
                LibraryCommand::Refresh => {}
                LibraryCommand::Session(_)
                | LibraryCommand::Position(_)
                | LibraryCommand::Listened(_)
                | LibraryCommand::ListeningReport(_)
                | LibraryCommand::CheckUp
                | LibraryCommand::AddFolderAndScan(_)
                | LibraryCommand::RelocateAndScan(_, _) => unreachable!(),
                LibraryCommand::ReplaceFolder(old, new) => library.replace_root(&old, &new)?,
                LibraryCommand::Reset(remove_folders) => library.reset(remove_folders)?,
                LibraryCommand::CleanArtwork => {
                    let snapshot = library.full_snapshot()?;
                    let mut songs = snapshot.songs;
                    songs.extend(snapshot.artwork.values().map(|cover| {
                        Arc::new(crate::model::Song {
                            cover: Some(cover.clone()),
                            ..Default::default()
                        })
                    }));
                    scanner::cleanup_covers(&paths.covers, &songs)?;
                }
                LibraryCommand::AddFolder(path) => library.add_root(&path)?,
                LibraryCommand::RemoveFolder(path) => library.remove_root(&path)?,
                LibraryCommand::SetFavorites(ids, value) => library.set_favorites(&ids, value)?,
                LibraryCommand::AddManyToPlaylist(id, songs) => {
                    library.add_many_to_playlist(id, &songs)?
                }
                LibraryCommand::Favorite(id) => library.favorite(id)?,
                LibraryCommand::Played(id) => library.played(id)?,
                LibraryCommand::Preferences(p) => library.save_preferences(&p)?,
                LibraryCommand::CreatePlaylist(name) => {
                    library.create_playlist(&name)?;
                }
                LibraryCommand::CreatePlaylistWith { name, songs, cover } => {
                    library.create_playlist_with(&name, &songs, cover.as_deref())?;
                }
                LibraryCommand::InsertEntry {
                    playlist,
                    song,
                    index,
                } => library.insert_entry(playlist, song, index)?,
                LibraryCommand::ClearListening => library.clear_listening()?,
                LibraryCommand::RenamePlaylist(id, name) => library.rename_playlist(id, &name)?,
                LibraryCommand::DeletePlaylist(id) => library.delete_playlist(id)?,
                LibraryCommand::AddToPlaylist(pl, song) => library.add_to_playlist(pl, song)?,
                LibraryCommand::RemoveEntry(id) => library.remove_entry(id)?,
                LibraryCommand::MoveEntry(pl, id, delta) => library.move_entry(pl, id, delta)?,
                LibraryCommand::Scan => {
                    last_scan = elapsed_ms().max(1);
                    dirty.store(0, Ordering::Relaxed);
                    let snapshot = library.full_snapshot()?;
                    let roots = snapshot.roots;
                    if roots.is_empty() {
                        anyhow::bail!("Add a music folder before scanning");
                    }
                    tx.send(LibraryEvent::ScanStarted)?;
                    let mut imported = 0;
                    let mut warnings = Vec::new();
                    let mut cancelled = false;
                    let mut existing_songs = snapshot.songs;
                    let mut next_preview = Instant::now() + Duration::from_secs(2);
                    for root in roots {
                        if cancel.load(Ordering::Relaxed) {
                            cancelled = true;
                            break;
                        }
                        let mut read = Vec::new();
                        let scan = scanner::scan_batched(
                            &root,
                            &paths.covers,
                            cancel,
                            &existing_songs,
                            &snapshot.preferences,
                            |p| {
                                let _ = tx.send(LibraryEvent::ScanProgress(p));
                            },
                            |batch| {
                                library.apply_scan(&root, &batch, &Default::default(), false)?;
                                read.extend(batch.into_iter().map(Arc::new));
                                // Show music as it arrives, spending little of the scan on it.
                                if Instant::now() >= next_preview {
                                    let started = Instant::now();
                                    send_snapshot(&library, &mut current, &Change::Everything, tx)?;
                                    let pause =
                                        (started.elapsed() * 20).max(Duration::from_secs(2));
                                    next_preview = Instant::now() + pause;
                                }
                                Ok(())
                            },
                        );
                        imported += read.len();
                        // Keep cached songs fresh across overlapping roots.
                        existing_songs.extend(read);
                        match scan {
                            Ok(scan) => {
                                warnings.extend(scan.warnings);
                                if scan.cancelled {
                                    cancelled = true;
                                    break;
                                }
                                library.apply_scan(&root, &[], &scan.seen, scan.can_prune)?;
                            }
                            Err(e) => warnings.push(format!("{}: {e:#}", root.display())),
                        }
                    }
                    tx.send(LibraryEvent::ScanFinished {
                        message: if cancelled {
                            "Scan cancelled. Tracks read so far were saved.".into()
                        } else {
                            format!(
                                "Scan complete: {}{}.",
                                if imported == 0 {
                                    "nothing new".into()
                                } else {
                                    format!("{} read", count_label(imported, "track"))
                                },
                                warning_suffix(warnings.len())
                            )
                        },
                        warnings,
                    })?;
                }
            }
            Ok(())
        })();
        if touches_config {
            config_dirty = true;
        }
        if let Err(e) = result {
            tx.send(LibraryEvent::Error(format!("{e:#}")))?;
        }
        send_snapshot(&library, &mut current, &change, tx)?;
    }
    Ok(())
}
