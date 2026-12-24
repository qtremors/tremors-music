// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Disk operations run on the library worker, never on the UI thread.
use super::{LibraryCommand as Command, LibraryEvent as Event};
use crate::{
    library::Library,
    metadata,
    model::{count_label, warning_suffix},
    playlist_file, scanner,
    settings::{AppPaths, path_starts_with},
};
use anyhow::{Context, Result, ensure};
use std::{collections::HashMap, path::PathBuf, time::Duration};

pub(super) struct Outcome {
    pub event: Event,
    pub mutates_library: bool,
    pub modified_music_files: bool,
}

pub(super) fn execute(
    command: &Command,
    library: &mut Library,
    paths: &AppPaths,
) -> Option<Result<Outcome>> {
    if !matches!(
        command,
        Command::Backup(_)
            | Command::ReadBackup(_)
            | Command::RestoreBackup(_)
            | Command::ReadLyrics(_)
            | Command::SaveLyrics(_)
            | Command::ReadMetadata(_)
            | Command::SaveMetadata(..)
            | Command::ApplyBatchMetadata(..)
            | Command::LoadPicture(..)
            | Command::SetArtwork(..)
            | Command::ImportPlaylist(_)
            | Command::ExportPlaylist(..)
    ) {
        return None;
    }
    Some((|| match command {
        Command::Backup(path) => {
            crate::backup::write(library, path)?;
            Ok(Outcome {
                event: Event::OperationFinished {
                    message: "Curation backup saved.".into(),
                    warnings: vec![],
                },
                mutates_library: false,
                modified_music_files: false,
            })
        }
        Command::ReadBackup(path) => Ok(Outcome {
            event: Event::BackupLoaded(Box::new(crate::backup::read(path)?)),
            mutates_library: false,
            modified_music_files: false,
        }),
        Command::RestoreBackup(restore) => Ok(Outcome {
            event: Event::BackupRestored {
                warnings: crate::backup::restore(library, paths, restore)?,
                preferences: restore
                    .preferences
                    .then(|| Box::new(restore.restored_preferences())),
            },
            mutates_library: true,
            modified_music_files: false,
        }),
        Command::ReadLyrics(id) => {
            let song = library
                .get_song(*id)?
                .context("Track is no longer in the library")?;
            Ok(Outcome {
                event: Event::LyricsLoaded(crate::lyrics::file::read(&song)?),
                mutates_library: false,
                modified_music_files: false,
            })
        }
        Command::SaveLyrics(document) => {
            let song = library
                .get_song(document.song_id)?
                .context("Track is no longer in the library")?;
            ensure!(
                ["lrc", "LRC", "ttml", "TTML", "txt", "TXT"]
                    .into_iter()
                    .any(|ext| song.path.with_extension(ext) == document.path),
                "Track changed location; reopen the lyric editor."
            );
            crate::lyrics::file::save(document)?;
            let song = scanner::read_song(&song.path, &paths.covers)?;
            library.apply_scan(
                song.path.parent().context("Missing parent folder")?,
                std::slice::from_ref(&song),
                &Default::default(),
                false,
            )?;
            Ok(Outcome {
                event: Event::LyricsSaved(crate::lyrics::file::read(&crate::model::Song {
                    id: document.song_id,
                    ..song
                })?),
                mutates_library: true,
                modified_music_files: true,
            })
        }
        Command::ReadMetadata(id) => {
            let song = library
                .get_song(*id)?
                .context("Track is no longer in the library")?;
            Ok(Outcome {
                event: Event::MetadataLoaded(Box::new(metadata::read(
                    *id,
                    &song.path,
                    &paths.covers,
                )?)),
                mutates_library: false,
                modified_music_files: false,
            })
        }
        Command::SaveMetadata(document, release) => {
            ensure!(
                library
                    .get_song(document.song_id)?
                    .is_some_and(|s| s.path == document.path),
                "Track changed location or left the library. Reopen the editor."
            );
            if let Some(release) = release {
                release
                    .recv_timeout(Duration::from_secs(3))
                    .context("Playback could not release the file. Try saving again.")?;
            }
            metadata::save(document)?;
            let song = scanner::read_song(&document.path, &paths.covers)?;
            library.apply_scan(
                document.path.parent().context("Missing parent directory")?,
                &[song],
                &Default::default(),
                false,
            )?;
            Ok(Outcome {
                event: Event::MetadataSaved(Box::new(metadata::read(
                    document.song_id,
                    &document.path,
                    &paths.covers,
                )?)),
                mutates_library: true,
                modified_music_files: true,
            })
        }
        Command::ApplyBatchMetadata(song_ids, patch, release) => {
            if let Some(release) = release {
                release
                    .recv_timeout(Duration::from_secs(3))
                    .context("Playback could not release the file. Try saving again.")?;
            }
            let mut updated = 0usize;
            let mut warnings = Vec::new();
            for &id in song_ids {
                let Some(song) = library.get_song(id)? else {
                    continue;
                };
                if song.is_cue_track() {
                    if warnings.len() < 20 {
                        warnings.push(format!(
                            "{}: CUE tracks are edited via their .cue sheet",
                            song.title
                        ));
                    }
                    continue;
                }
                match metadata::apply_batch_patch(&song.path, patch, &paths.covers) {
                    Ok(()) => {
                        if let Ok(fresh) = scanner::read_song(&song.path, &paths.covers)
                            && let Some(parent) =
                                fresh.path.parent().map(std::path::Path::to_path_buf)
                        {
                            let _ =
                                library.apply_scan(&parent, &[fresh], &Default::default(), false);
                        }
                        updated += 1;
                    }
                    Err(e) => {
                        if warnings.len() < 20 {
                            warnings.push(format!("{}: {e:#}", song.path.display()));
                        }
                    }
                }
            }
            Ok(Outcome {
                event: Event::OperationFinished {
                    message: format!(
                        "Updated metadata on {updated} track{}{}",
                        if updated == 1 { "" } else { "s" },
                        if warnings.is_empty() {
                            String::new()
                        } else {
                            format!(" ({} warnings)", warnings.len())
                        }
                    ),
                    warnings,
                },
                mutates_library: updated > 0,
                modified_music_files: updated > 0,
            })
        }
        Command::LoadPicture(id, path) => Ok(Outcome {
            event: Event::PictureLoaded(*id, metadata::load_artwork(path, &paths.covers)?),
            mutates_library: false,
            modified_music_files: false,
        }),
        Command::SetArtwork(key, path) => {
            let cover = path
                .as_ref()
                .map(|p| metadata::cache_artwork_file(p, &paths.covers))
                .transpose()?;
            library.set_artwork(key, cover.as_deref())?;
            Ok(Outcome {
                event: Event::OperationFinished {
                    message: "Artwork updated.".into(),
                    warnings: vec![],
                },
                mutates_library: true,
                modified_music_files: false,
            })
        }
        Command::ImportPlaylist(path) => {
            let imported = playlist_file::read(path)?;
            let snapshot = library.full_snapshot()?;
            let by_path: HashMap<_, _> = snapshot
                .songs
                .iter()
                .map(|s| (s.path.as_path(), s.as_ref()))
                .collect();
            let mut newly_read: HashMap<PathBuf, crate::model::Song> = HashMap::new();
            let mut warnings = imported.warnings;
            let mut suppressed = 0usize;
            let mut push_warn = |msg: String| {
                if warnings.len() < 100 {
                    warnings.push(msg);
                } else {
                    suppressed += 1;
                }
            };
            let mut songs = Vec::new();
            for entry_path in imported.paths {
                if let Some(song) = by_path.get(entry_path.as_path()) {
                    songs.push((*song).clone());
                    continue;
                }
                if !scanner::supported(&entry_path) {
                    push_warn(format!(
                        "Unsupported audio format: {}",
                        entry_path.display()
                    ));
                    continue;
                }
                if snapshot.preferences.is_path_excluded(&entry_path) {
                    push_warn(format!("Excluded folder skipped: {}", entry_path.display()));
                    continue;
                }
                if !snapshot.roots.is_empty()
                    && !snapshot
                        .roots
                        .iter()
                        .any(|root| path_starts_with(&entry_path, root))
                {
                    push_warn(format!("Outside music folders: {}", entry_path.display()));
                    continue;
                }
                if let Some(cached) = newly_read.get(&entry_path) {
                    songs.push(cached.clone());
                    continue;
                }
                match scanner::read_song(&entry_path, &paths.covers) {
                    Ok(song) => {
                        newly_read.insert(entry_path, song.clone());
                        songs.push(song);
                    }
                    Err(error) => push_warn(format!("{}: {error:#}", entry_path.display())),
                }
            }
            if suppressed > 0 {
                warnings.push(format!("... and {suppressed} more import warnings"));
            }
            ensure!(
                !songs.is_empty(),
                "No supported music files could be imported"
            );
            library.import_playlist(&imported.name, &songs)?;
            Ok(Outcome {
                event: Event::OperationFinished {
                    message: format!(
                        "Imported {} into {}{}.",
                        count_label(songs.len(), "track"),
                        imported.name,
                        warning_suffix(warnings.len())
                    ),
                    warnings,
                },
                mutates_library: true,
                modified_music_files: false,
            })
        }
        Command::ExportPlaylist(id, path, relative) => {
            let snapshot = library.full_snapshot()?;
            let playlist = snapshot
                .playlists
                .iter()
                .find(|p| p.id == *id)
                .context("Playlist no longer exists")?;
            let by_id: HashMap<_, _> = snapshot.songs.iter().map(|s| (s.id, s.as_ref())).collect();
            let songs: Vec<_> = playlist
                .entries
                .iter()
                .filter_map(|e| by_id.get(&e.song_id).map(|s| (*s).clone()))
                .collect();
            playlist_file::write(path, &songs, *relative)?;
            Ok(Outcome {
                event: Event::OperationFinished {
                    message: format!(
                        "Exported {} to {}.",
                        count_label(songs.len(), "track"),
                        path.display()
                    ),
                    warnings: vec![],
                },
                mutates_library: false,
                modified_music_files: false,
            })
        }
        _ => unreachable!(),
    })())
}
