// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Portable UTF-8 M3U playlists. Entries preserve order and duplicates.

use crate::{file_io::atomic_write, model::Song};
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::Read,
    path::{Component, Path, PathBuf},
};

const MAX_PLAYLIST_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug)]
pub struct ImportedPlaylist {
    pub name: String,
    pub paths: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

pub fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir
                if matches!(result.components().next_back(), Some(Component::Normal(_))) =>
            {
                result.pop();
            }
            Component::ParentDir if result.has_root() => {}
            _ => result.push(component.as_os_str()),
        }
    }
    result
}

const MAX_PLAYLIST_WARNINGS: usize = 100;

fn push_warning(warnings: &mut Vec<String>, suppressed: &mut usize, message: String) {
    if warnings.len() < MAX_PLAYLIST_WARNINGS {
        warnings.push(message);
    } else {
        *suppressed += 1;
    }
}

pub fn read(path: &Path) -> Result<ImportedPlaylist> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_PLAYLIST_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PLAYLIST_BYTES {
        bail!("Playlist exceeds the 8 MiB limit");
    }
    let text = std::str::from_utf8(&bytes)
        .context("Save this playlist as UTF-8 M3U/M3U8 before importing")?;
    let parent = dunce::canonicalize(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Imported playlist");
    let mut playlist = ImportedPlaylist {
        name: stem.chars().take(120).collect(),
        paths: Vec::new(),
        warnings: Vec::new(),
    };
    let mut suppressed = 0usize;
    for (index, raw_line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let is_file_url = line.len() >= 5 && line.as_bytes()[..5].eq_ignore_ascii_case(b"file:");
        let entry = if is_file_url {
            match url::Url::parse(line)
                .ok()
                .and_then(|url| url.to_file_path().ok())
            {
                Some(path) => path,
                None => {
                    push_warning(
                        &mut playlist.warnings,
                        &mut suppressed,
                        format!("Line {}: unsupported file URL", index + 1),
                    );
                    continue;
                }
            }
        } else if line.contains("://") {
            push_warning(
                &mut playlist.warnings,
                &mut suppressed,
                format!("Line {}: only local music files can be imported", index + 1),
            );
            continue;
        } else {
            #[cfg(not(windows))]
            {
                let bytes = line.as_bytes();
                let windows_drive = bytes.len() >= 3
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && matches!(bytes[2], b'\\' | b'/');
                if windows_drive || line.starts_with("\\\\") {
                    push_warning(
                        &mut playlist.warnings,
                        &mut suppressed,
                        format!(
                            "Line {}: this path belongs to another operating system",
                            index + 1
                        ),
                    );
                    continue;
                }
            }
            if parent.join(line).is_file() {
                PathBuf::from(line)
            } else {
                PathBuf::from(line.replace('\\', "/"))
            }
        };
        let joined = if entry.is_absolute() {
            entry
        } else {
            parent.join(entry)
        };
        // Resolve symlinks on the real path before falling back to lexical normalization so
        // `symlink_dir/../track.flac` resolves through the symlink target's parent.
        let resolved =
            dunce::canonicalize(&joined).or_else(|_| dunce::canonicalize(normalize(&joined)));
        match resolved {
            Ok(path) if path.is_file() => playlist.paths.push(path),
            _ => push_warning(
                &mut playlist.warnings,
                &mut suppressed,
                format!("Missing file: {}", normalize(&joined).display()),
            ),
        }
    }
    if suppressed > 0 {
        playlist
            .warnings
            .push(format!("... and {suppressed} more playlist warnings"));
    }
    if playlist.paths.is_empty() {
        bail!(
            "No readable local music files in this playlist. {}",
            playlist.warnings.first().cloned().unwrap_or_default()
        );
    }
    Ok(playlist)
}

fn relative_path(path: &Path, parent: &Path) -> Option<PathBuf> {
    let path: Vec<_> = path.components().collect();
    let base: Vec<_> = parent.components().collect();
    if path.first() != base.first() {
        return None;
    }
    let common = path.iter().zip(&base).take_while(|(a, b)| a == b).count();
    let mut relative = PathBuf::new();
    for _ in common..base.len() {
        relative.push("..");
    }
    for component in &path[common..] {
        relative.push(component.as_os_str());
    }
    Some(relative)
}

pub fn write(path: &Path, songs: &[Song], relative: bool) -> Result<()> {
    ensure!(
        path.extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "m3u" | "m3u8")),
        "Choose a .m3u or .m3u8 playlist filename"
    );
    let parent = dunce::canonicalize(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    let mut content = String::from("#EXTM3U\n");
    for song in songs {
        let source = dunce::canonicalize(&song.path)
            .with_context(|| format!("Music file is unavailable: {}", song.path.display()))?;
        let exported = if relative {
            relative_path(&source, &parent).unwrap_or(source)
        } else {
            source
        };
        let is_relative = !exported.is_absolute();
        let name = format!("{} - {}", song.artist, song.title).replace(['\r', '\n'], " ");
        let entry = exported
            .to_str()
            .context("Playlist paths must be valid Unicode")?;
        if entry.contains(['\r', '\n']) {
            bail!("A music path contains a line break and cannot be exported");
        }
        #[cfg(windows)]
        let entry = entry.replace('\\', "/");
        // Prefix relative names starting with '#', whitespace, or 'file:' so M3U import cannot
        // misread them as comments, trimmed paths, or file URLs.
        let needs_dot_prefix = is_relative
            && (entry.starts_with('#')
                || entry.chars().next().is_some_and(char::is_whitespace)
                || (entry.len() >= 5 && entry.as_bytes()[..5].eq_ignore_ascii_case(b"file:")));
        content.push_str(&format!(
            "#EXTINF:{},{}\n{}{}\n",
            song.duration.max(0.) as u64,
            name,
            if needs_dot_prefix { "./" } else { "" },
            entry
        ));
    }
    atomic_write(path, content.as_bytes())
}
