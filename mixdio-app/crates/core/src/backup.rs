// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Versioned curation archives. Track paths are portable identities; database IDs stay local.
use crate::{
    file_io,
    library::Library,
    settings::{AppPaths, Preferences},
};
use anyhow::{Context, Result, ensure};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ARTWORK_ITEMS: usize = 2_000;
const MAX_TOTAL_PLAYLIST_TRACKS: usize = 500_000;
const MAX_RESTORE_WARNINGS: usize = 100;
/// Most recent listens kept in an archive, bounding its size.
const MAX_LISTENS: usize = 100_000;

/// Compact base64 serde for `Vec<u8>` artwork (avoids ~3.57x JSON integer array bloat) while
/// still deserializing legacy v1 integer arrays transparently.
mod base64_bytes {
    use serde::{Deserializer, Serializer, de};

    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        serializer.serialize_str(&out)
    }

    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    fn decode(input: &str) -> Result<Vec<u8>, &'static str> {
        let raw = input.as_bytes();
        if !raw.len().is_multiple_of(4) {
            return Err("invalid base64 length");
        }
        let mut out = Vec::with_capacity((raw.len() / 4) * 3);
        for (idx, chunk) in raw.as_chunks::<4>().0.iter().enumerate() {
            let a = val(chunk[0]).ok_or("invalid base64")?;
            let b = val(chunk[1]).ok_or("invalid base64")?;
            let is_last = (idx + 1) * 4 == raw.len();
            if chunk[2] == b'=' {
                if !is_last || chunk[3] != b'=' {
                    return Err("invalid base64 padding");
                }
                out.push((a << 2) | (b >> 4));
            } else if chunk[3] == b'=' {
                if !is_last {
                    return Err("invalid base64 padding");
                }
                let c = val(chunk[2]).ok_or("invalid base64")?;
                out.push((a << 2) | (b >> 4));
                out.push((b << 4) | (c >> 2));
            } else {
                let c = val(chunk[2]).ok_or("invalid base64")?;
                let d = val(chunk[3]).ok_or("invalid base64")?;
                out.push((a << 2) | (b >> 4));
                out.push((b << 4) | (c >> 2));
                out.push((c << 6) | d);
            }
        }
        Ok(out)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        struct Visitor;
        impl<'de> de::Visitor<'de> for Visitor {
            type Value = Vec<u8>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a base64 string or byte array")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Vec<u8>, E> {
                decode(v).map_err(E::custom)
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
                let mut out = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(8 * 1024 * 1024));
                while let Some(b) = seq.next_element::<u8>()? {
                    out.push(b);
                }
                Ok(out)
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Backup {
    pub version: u32,
    pub created_at: i64,
    pub roots: Vec<PathBuf>,
    pub preferences: Preferences,
    pub songs: Vec<TrackCuration>,
    pub playlists: Vec<SavedPlaylist>,
    pub artwork: Vec<SavedArtwork>,
    /// Absent from archives written before listening history existed.
    #[serde(default)]
    pub listens: Vec<SavedListen>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedListen {
    /// Index into `songs`.
    pub track: usize,
    pub at: i64,
    pub seconds: f64,
    pub counted: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackCuration {
    pub path: PathBuf,
    pub favorite: bool,
    pub play_count: u32,
    pub last_played: Option<i64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedPlaylist {
    pub name: String,
    pub tracks: Vec<PathBuf>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedArtwork {
    pub artist: Option<String>,
    pub playlist: Option<usize>,
    #[serde(with = "base64_bytes")]
    pub bytes: Vec<u8>,
}
#[derive(Clone, Debug)]
pub struct Restore {
    pub backup: Backup,
    pub remap: Option<(PathBuf, PathBuf)>,
    pub preferences: bool,
}

fn split_portable_segments(path: &Path) -> Vec<String> {
    let raw = path.to_string_lossy();
    raw.split(['/', '\\'])
        .filter(|s| !s.is_empty() && *s != ".")
        .map(str::to_owned)
        .collect()
}

impl Restore {
    pub fn restored_preferences(&self) -> Preferences {
        let mut preferences = self.backup.preferences.clone();
        preferences.excluded_folders = preferences
            .excluded_folders
            .iter()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| self.path(p))
            .collect();
        preferences.lyric_offsets = preferences
            .lyric_offsets
            .into_iter()
            .map(|(path, offset)| (self.path(&path), offset.clamp(-10_000, 10_000)))
            .collect();
        preferences.sanitized()
    }
    pub fn path(&self, path: &Path) -> PathBuf {
        let Some((old, new)) = &self.remap else {
            return path.to_path_buf();
        };
        if let Ok(relative) = path.strip_prefix(old) {
            return new.join(relative);
        }
        // Cross-OS fallback: normalize '/' and '\' separators so Windows backups can be mapped
        // onto Linux paths and vice versa.
        let path_segs = split_portable_segments(path);
        let old_segs = split_portable_segments(old);
        if !old_segs.is_empty() && path_segs.len() >= old_segs.len() {
            let prefix_matches = path_segs
                .iter()
                .zip(&old_segs)
                .all(|(a, b)| a.eq_ignore_ascii_case(b));
            if prefix_matches {
                let mut mapped = new.clone();
                for seg in &path_segs[old_segs.len()..] {
                    mapped.push(seg);
                }
                return mapped;
            }
        }
        path.to_path_buf()
    }
}

pub fn write(library: &Library, destination: &Path) -> Result<()> {
    ensure!(
        destination
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mixdio-backup")),
        "Choose a .mixdio-backup file; music files cannot be overwritten."
    );
    let snapshot = library.full_snapshot()?;
    let by_id: HashMap<_, _> = snapshot.songs.iter().map(|s| (s.id, &s.path)).collect();
    let mut artwork = Vec::new();
    for (key, path) in &snapshot.artwork {
        let (artist, playlist) = if let Some(artist) = key.strip_prefix("artist:") {
            (Some(artist.to_owned()), None)
        } else if let Some(id) = key
            .strip_prefix("playlist:")
            .and_then(|id| id.parse::<i64>().ok())
        {
            // Skip orphaned playlist:<id> artwork overrides whose playlist no longer exists.
            let Some(index) = snapshot.playlists.iter().position(|p| p.id == id) else {
                continue;
            };
            (None, Some(index))
        } else {
            continue;
        };
        // Skip cover files missing from disk instead of aborting the entire backup.
        let Ok(meta) = std::fs::metadata(path) else {
            continue;
        };
        ensure!(
            meta.len() <= 8 * 1024 * 1024,
            "Custom artwork exceeds the backup size limit"
        );
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        artwork.push(SavedArtwork {
            artist,
            playlist,
            bytes,
        });
    }
    let index_by_id: HashMap<i64, usize> = snapshot
        .songs
        .iter()
        .enumerate()
        .map(|(index, song)| (song.id, index))
        .collect();
    let mut listens = library
        .connection
        .prepare(
            "SELECT song_id,started_at,seconds,counted FROM listens WHERE song_id IS NOT NULL ORDER BY started_at DESC LIMIT ?",
        )?
        .query_map([MAX_LISTENS as i64], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                SavedListen {
                    track: 0,
                    at: row.get(1)?,
                    seconds: (row.get::<_, f64>(2)? * 10.).round() / 10.,
                    counted: row.get(3)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter_map(|(song, listen)| {
            let track = *index_by_id.get(&song)?;
            Some(SavedListen { track, ..listen })
        })
        .collect::<Vec<_>>();
    listens.reverse();
    let archive = Backup {
        version: 1,
        created_at: crate::model::now(),
        roots: snapshot.roots,
        preferences: snapshot.preferences.sanitized(),
        songs: snapshot
            .songs
            .iter()
            .map(|s| TrackCuration {
                path: s.path.clone(),
                favorite: s.favorite,
                play_count: s.play_count,
                last_played: s.last_played,
            })
            .collect(),
        playlists: snapshot
            .playlists
            .iter()
            .map(|pl| SavedPlaylist {
                name: pl.name.clone(),
                tracks: pl
                    .entries
                    .iter()
                    .filter_map(|e| by_id.get(&e.song_id).map(|p| (*p).clone()))
                    .collect(),
            })
            .collect(),
        artwork,
        listens,
    };
    let bytes = serde_json::to_vec(&archive)?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "Backup exceeds the 32 MiB limit"
    );
    file_io::atomic_write(destination, &bytes)
}

pub fn read(path: &Path) -> Result<Backup> {
    use std::io::Read;
    ensure!(
        std::fs::metadata(path)?.len() <= MAX_BYTES,
        "Backup exceeds the 32 MiB limit"
    );
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "Backup exceeds the 32 MiB limit"
    );
    let backup: Backup = serde_json::from_slice(&bytes).context("Invalid curation backup")?;
    validate(&backup)?;
    Ok(backup)
}
fn validate(backup: &Backup) -> Result<()> {
    ensure!(
        backup.version == 1,
        "Unsupported backup version {}",
        backup.version
    );
    ensure!(
        backup.songs.len() <= 200_000
            && backup.playlists.len() <= 10_000
            && backup.artwork.len() <= MAX_ARTWORK_ITEMS
            && backup.listens.len() <= MAX_LISTENS,
        "Backup contains too many records"
    );
    ensure!(
        backup
            .listens
            .iter()
            .all(|l| l.track < backup.songs.len() && l.seconds.is_finite() && l.seconds >= 0.),
        "Invalid listening history in backup"
    );
    let mut total_tracks = 0usize;
    for pl in &backup.playlists {
        ensure!(
            !pl.name.trim().is_empty() && pl.name.chars().count() <= 120,
            "Invalid playlist name in backup"
        );
        total_tracks = total_tracks.saturating_add(pl.tracks.len());
        ensure!(
            total_tracks <= MAX_TOTAL_PLAYLIST_TRACKS,
            "Backup contains too many playlist entries"
        );
    }
    for art in &backup.artwork {
        ensure!(
            art.bytes.len() <= 8 * 1024 * 1024 && art.artist.is_some() != art.playlist.is_some(),
            "Invalid artwork in backup"
        );
        if let Some(index) = art.playlist {
            ensure!(
                index < backup.playlists.len(),
                "Invalid artwork playlist reference"
            );
        }
    }
    Ok(())
}

pub fn restore(library: &mut Library, paths: &AppPaths, restore: &Restore) -> Result<Vec<String>> {
    validate(&restore.backup)?;
    let snapshot = library.full_snapshot()?;
    let by_path: HashMap<_, _> = snapshot.songs.iter().map(|s| (&s.path, s.id)).collect();
    let mut warnings = Vec::new();
    let mut suppressed_warnings = 0usize;
    let matched = restore
        .backup
        .songs
        .iter()
        .filter(|s| by_path.contains_key(&restore.path(&s.path)))
        .count();
    ensure!(
        matched > 0 || restore.backup.songs.is_empty(),
        "No backup tracks match this library. Scan your music folders or adjust the folder mapping first."
    );
    let mut images = Vec::new();
    let mut image_bytes = 0usize;
    // Validate and thumbnail every image before changing either files or the database. Never use archive filenames.
    for art in &restore.backup.artwork {
        let mut reader =
            image::ImageReader::new(std::io::Cursor::new(&art.bytes)).with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode().context("Invalid backup artwork")?;
        let mut png = std::io::Cursor::new(Vec::new());
        image
            .thumbnail(512, 512)
            .write_to(&mut png, image::ImageFormat::Png)?;
        image_bytes = image_bytes.saturating_add(png.get_ref().len());
        ensure!(
            image_bytes as u64 <= MAX_BYTES,
            "Restored artwork exceeds the 32 MiB limit"
        );
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        png.get_ref().hash(&mut hash);
        let path = paths.covers.join(format!("{:016x}.png", hash.finish()));
        images.push((art, path, png.into_inner()));
    }
    if !images.is_empty() {
        std::fs::create_dir_all(&paths.covers)?;
        for (_, path, bytes) in &images {
            file_io::atomic_write(path, bytes)?;
        }
    }
    let tx = library.connection.transaction()?;
    for song in &restore.backup.songs {
        if let Some(id) = by_path.get(&restore.path(&song.path)) {
            // Merging twice never doubles play counts or erases existing favorites.
            tx.execute(
                "UPDATE songs SET favorite=MAX(favorite,?),play_count=MAX(play_count,?),last_played=CASE WHEN last_played IS NULL THEN ? WHEN ? IS NULL THEN last_played ELSE MAX(last_played,?) END WHERE id=?",
                params![
                    song.favorite,
                    song.play_count,
                    song.last_played,
                    song.last_played,
                    song.last_played,
                    id
                ],
            )?;
        } else if warnings.len() < MAX_RESTORE_WARNINGS {
            warnings.push(format!(
                "Not in library: {}",
                restore.path(&song.path).display()
            ));
        } else {
            suppressed_warnings += 1;
        }
    }
    for listen in &restore.backup.listens {
        if let Some(id) = by_path.get(&restore.path(&restore.backup.songs[listen.track].path)) {
            // The same moment is never recorded twice, so repeated restores change nothing.
            tx.execute(
                "INSERT INTO listens(song_id,title,artist,album,album_artist,started_at,seconds,counted)
                 SELECT id,title,artist,album,album_artist,?2,?3,?4 FROM songs WHERE id=?1
                 AND NOT EXISTS(SELECT 1 FROM listens WHERE song_id=?1 AND started_at=?2)",
                params![id, listen.at, listen.seconds, listen.counted],
            )?;
        }
    }
    if suppressed_warnings > 0 {
        warnings.push(format!(
            "... and {suppressed_warnings} more tracks not in this library"
        ));
    }
    let mut playlists = Vec::new();
    for pl in &restore.backup.playlists {
        tx.execute("INSERT INTO playlists(name) VALUES(?)", [pl.name.trim()])?;
        let id = tx.last_insert_rowid();
        playlists.push(id);
        for (position, path) in pl.tracks.iter().enumerate() {
            if let Some(song) = by_path.get(&restore.path(path)) {
                tx.execute(
                    "INSERT INTO playlist_entries(playlist_id,song_id,position) VALUES(?,?,?)",
                    params![id, song, position as i64],
                )?;
            }
        }
    }
    for (art, path, _) in images {
        let key = if let Some(artist) = &art.artist {
            format!("artist:{artist}")
        } else if let Some(index) = art.playlist {
            format!("playlist:{}", playlists[index])
        } else {
            continue;
        };
        tx.execute(
            "INSERT INTO artwork_overrides(key,cover) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET cover=excluded.cover",
            params![key, crate::library::encode_path(&path)],
        )?;
    }
    if restore.preferences {
        tx.execute(
            "INSERT INTO settings(key,value) VALUES('preferences',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [serde_json::to_string(&restore.restored_preferences())?],
        )?;
    }
    tx.commit()?;
    Ok(warnings)
}
