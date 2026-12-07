// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Conflict-aware local lyric documents. Audio files are never modified here.
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};
#[derive(Clone, Debug)]
pub struct Document {
    pub song_id: i64,
    pub path: PathBuf,
    pub text: String,
    original: Option<Vec<u8>>,
}
const SIDECAR_EXTENSIONS: &[&str] = &["lrc", "LRC", "ttml", "TTML", "txt", "TXT"];

pub(crate) fn find_sidecar(song_path: &Path) -> Option<PathBuf> {
    let mut first_existing = None;
    for ext in SIDECAR_EXTENSIONS {
        let candidate = song_path.with_extension(ext);
        let Ok(meta) = std::fs::symlink_metadata(&candidate) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        if first_existing.is_none() {
            first_existing = Some(candidate.clone());
        }
        // Prefer the first non-empty sidecar (matching scanner.rs), so an empty .lrc does not
        // hide a populated .ttml or .txt sidecar.
        if let Ok(text) = std::fs::read_to_string(&candidate)
            && !text.trim().is_empty()
        {
            return Some(candidate);
        }
    }
    first_existing
}

fn existing(path: &Path) -> Result<Option<Vec<u8>>> {
    use std::io::Read;
    match std::fs::symlink_metadata(path) {
        Ok(meta) => ensure!(
            !meta.file_type().is_symlink(),
            "Edit the original lyric file rather than a symbolic link"
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut bytes = Vec::new();
    file.take(2_000_001).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 2_000_000, "Lyrics exceed the 2 MB limit");
    Ok(Some(bytes))
}

fn is_lyric_extension(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        e.eq_ignore_ascii_case("lrc")
            || e.eq_ignore_ascii_case("ttml")
            || e.eq_ignore_ascii_case("txt")
    })
}

fn looks_like_ttml(text: &str) -> bool {
    let trimmed = text.strip_prefix('\u{FEFF}').unwrap_or(text).trim_start();
    (trimmed.len() >= 5 && trimmed.as_bytes()[..5].eq_ignore_ascii_case(b"<?xml"))
        || (trimmed.len() >= 3
            && trimmed.as_bytes()[..3].eq_ignore_ascii_case(b"<tt")
            && trimmed
                .as_bytes()
                .get(3)
                .is_none_or(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/' | b':')))
}

pub fn read(song: &crate::model::Song) -> Result<Document> {
    let path = find_sidecar(&song.path).unwrap_or_else(|| song.path.with_extension("lrc"));
    let original = existing(&path)?;
    let text = original
        .as_ref()
        .map(|b| String::from_utf8(b.clone()))
        .transpose()
        .context("Lyrics must be UTF-8")?
        .unwrap_or_else(|| song.details.lyrics.clone());
    Ok(Document {
        song_id: song.id,
        path,
        text,
        original,
    })
}

pub fn save(document: &Document) -> Result<()> {
    ensure!(
        is_lyric_extension(&document.path),
        "Choose a lyric sidecar file"
    );
    ensure!(
        document.text.len() <= 2_000_000,
        "Lyrics exceed the 2 MB limit"
    );
    let is_ttml_ext = document
        .path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ttml"));
    if is_ttml_ext || looks_like_ttml(&document.text) {
        let xml = document
            .text
            .strip_prefix('\u{FEFF}')
            .unwrap_or(&document.text);
        ensure!(
            super::xml_depth_ok(xml, 64),
            "TTML nesting exceeds supported depth"
        );
        roxmltree::Document::parse(xml).context("TTML is not valid XML")?;
    }
    ensure!(
        existing(&document.path)? == document.original,
        "This lyric file changed outside Tremors Music. Reopen the editor before saving."
    );
    crate::file_io::atomic_write(&document.path, document.text.as_bytes())
}
