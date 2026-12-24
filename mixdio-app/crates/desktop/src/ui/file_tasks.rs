// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Native pickers only select paths; worker commands perform all file I/O.
use super::*;
#[derive(Clone)]
pub(super) enum FileTask {
    Backup,
    RestoreBackup,
    ImportPlaylist,
    ExportPlaylist(i64, bool),
    Artwork(String),
    MetadataPicture(i64),
    /// A cover for every file being edited together.
    BatchCover,
    ExcludeFolder,
    ImportAutoEq,
}
impl MusicApp {
    pub(in crate::ui) fn pick_file(&mut self, task: FileTask) {
        if self.picking_file {
            return;
        }
        self.picking_file = true;
        let sender = self.file_tx.clone();
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new();
            let path = match &task {
                FileTask::Backup => dialog
                    .add_filter("Library curation", &["mixdio-backup"])
                    .set_file_name("library.mixdio-backup")
                    .save_file(),
                FileTask::RestoreBackup => dialog
                    .add_filter("Library curation", &["mixdio-backup", "tremors-backup"])
                    .pick_file(),
                FileTask::ImportPlaylist => dialog
                    .add_filter("Local playlists", &["m3u", "m3u8"])
                    .pick_file(),
                FileTask::ExportPlaylist(_, _) => dialog
                    .add_filter("UTF-8 playlist", &["m3u8"])
                    .set_file_name("playlist.m3u8")
                    .save_file(),
                FileTask::Artwork(_) | FileTask::MetadataPicture(_) | FileTask::BatchCover => {
                    dialog
                        .add_filter("Artwork", &["jpg", "jpeg", "png", "webp"])
                        .pick_file()
                }
                FileTask::ExcludeFolder => dialog.pick_folder(),
                FileTask::ImportAutoEq => dialog
                    .add_filter("AutoEQ / Equalizer APO", &["txt"])
                    .pick_file(),
            };
            let _ = sender.send((task, path));
        });
    }
    pub(in crate::ui) fn poll_files(&mut self) -> bool {
        let mut changed = false;
        while let Ok((task, path)) = self.file_rx.try_recv() {
            changed = true;
            self.picking_file = false;
            let Some(path) = path else {
                continue;
            };
            match task {
                FileTask::Backup => {
                    let path = if path
                        .extension()
                        .is_none_or(|ext| !ext.eq_ignore_ascii_case("mixdio-backup"))
                    {
                        let mut os = path.into_os_string();
                        os.push(".mixdio-backup");
                        PathBuf::from(os)
                    } else {
                        path
                    };
                    self.send_library(LibraryCommand::Backup(path))
                }
                FileTask::RestoreBackup => self.send_library(LibraryCommand::ReadBackup(path)),
                FileTask::ImportPlaylist => {
                    self.status = "Importing playlist…".into();
                    self.send_library(LibraryCommand::ImportPlaylist(path));
                }
                FileTask::ExportPlaylist(id, relative) => {
                    let path = if path.extension().is_none_or(|ext| {
                        !ext.eq_ignore_ascii_case("m3u") && !ext.eq_ignore_ascii_case("m3u8")
                    }) {
                        let mut os = path.into_os_string();
                        os.push(".m3u8");
                        PathBuf::from(os)
                    } else {
                        path
                    };
                    self.send_library(LibraryCommand::ExportPlaylist(id, path, relative))
                }
                FileTask::Artwork(key) => {
                    self.send_library(LibraryCommand::SetArtwork(key, Some(path)))
                }
                FileTask::MetadataPicture(id) if self.page == Page::Metadata(id) => {
                    self.send_library(LibraryCommand::LoadPicture(id, path))
                }
                FileTask::MetadataPicture(_) => {}
                FileTask::BatchCover => self.set_batch_cover(path),
                FileTask::ExcludeFolder => {
                    if let Some(normalized) = Preferences::normalize_excluded_folder(&path)
                        && !self.preferences.excluded_folders.contains(&normalized)
                    {
                        self.preferences.excluded_folders.push(normalized);
                        self.persist_modes();
                    }
                }
                FileTask::ImportAutoEq => match std::fs::read_to_string(&path) {
                    Ok(content) => {
                        match mixdio_core::playback::effects::parse_autoeq_txt(&content) {
                            Ok((preamp, bands)) => {
                                let name = path
                                    .file_stem()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| "AutoEQ".into());
                                self.preferences.audio_effects.enabled = true;
                                self.preferences.audio_effects.mode =
                                    mixdio_core::playback::effects::EqMode::Parametric;
                                self.preferences.audio_effects.preamp_db = preamp;
                                self.preferences.audio_effects.parametric = bands;
                                self.preferences.audio_effects.parametric_profile = name.clone();
                                self.send_audio(AudioCommand::Effects(
                                    self.preferences.audio_effects.clone(),
                                ));
                                self.persist_modes();
                                self.status = format!(
                                    "Imported AutoEQ profile \"{name}\" ({} filters, {preamp:+.1} dB preamp).",
                                    self.preferences.audio_effects.parametric.len()
                                );
                            }
                            Err(err) => self.status = err,
                        }
                    }
                    Err(err) => self.status = format!("Cannot read preset file: {err}"),
                },
            }
        }
        changed
    }
}
