// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use crate::{
    model::{Playlist, PlaylistEntry, Snapshot, Song, now},
    queue::QueueState,
    settings::{Preferences, path_starts_with},
};
use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub struct Library {
    pub(crate) connection: Connection,
}

const SCHEMA_VERSION: i32 = 6;
const SONG_COLUMNS: &str = "id,path,title,artist,album,album_artist,genre,year,track,disc,duration,cover,favorite,play_count,added_at,last_played,metadata";

/// Store valid UTF-8 paths verbatim for full backward compatibility; encode non-UTF-8 Unix bytes
/// or unpaired Windows UTF-16 surrogates with a NUL-prefixed sentinel (impossible in real OS paths).
pub(crate) fn encode_path(path: &Path) -> String {
    if let Some(s) = path.to_str()
        && !s.starts_with('\0')
    {
        return s.to_owned();
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let bytes = path.as_os_str().as_bytes();
        let mut out = String::with_capacity(3 + bytes.len() * 2);
        out.push_str("\0u:");
        for b in bytes {
            use std::fmt::Write;
            let _ = write!(&mut out, "{b:02x}");
        }
        out
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let units: Vec<u16> = path.as_os_str().encode_wide().collect();
        let mut out = String::with_capacity(3 + units.len() * 4);
        out.push_str("\0w:");
        for u in units {
            use std::fmt::Write;
            let _ = write!(&mut out, "{u:04x}");
        }
        out
    }
    #[cfg(not(any(unix, windows)))]
    {
        path.to_string_lossy().into_owned()
    }
}

pub(crate) fn decode_path(raw: &str) -> PathBuf {
    #[cfg(unix)]
    if let Some(hex) = raw.strip_prefix("\0u:")
        && hex.len().is_multiple_of(2)
    {
        use std::os::unix::ffi::OsStringExt;
        let mut bytes = Vec::with_capacity(hex.len() / 2);
        let mut ok = true;
        for chunk in hex.as_bytes().as_chunks::<2>().0 {
            if let Ok(s) = std::str::from_utf8(chunk)
                && let Ok(b) = u8::from_str_radix(s, 16)
            {
                bytes.push(b);
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            return PathBuf::from(std::ffi::OsString::from_vec(bytes));
        }
    }
    #[cfg(windows)]
    if let Some(hex) = raw.strip_prefix("\0w:")
        && hex.len().is_multiple_of(4)
    {
        use std::os::windows::ffi::OsStringExt;
        let mut units = Vec::with_capacity(hex.len() / 4);
        let mut ok = true;
        for chunk in hex.as_bytes().as_chunks::<4>().0 {
            if let Ok(s) = std::str::from_utf8(chunk)
                && let Ok(u) = u16::from_str_radix(s, 16)
            {
                units.push(u);
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            return PathBuf::from(std::ffi::OsString::from_wide(&units));
        }
    }
    PathBuf::from(raw)
}

fn song_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Song> {
    Ok(Song {
        id: row.get(0)?,
        path: decode_path(&row.get::<_, String>(1)?),
        title: row.get(2)?,
        artist: row.get(3)?,
        album: row.get(4)?,
        album_artist: row.get(5)?,
        genre: row.get(6)?,
        year: row.get(7)?,
        track: row.get(8)?,
        disc: row.get(9)?,
        duration: row.get(10)?,
        cover: row.get::<_, Option<String>>(11)?.map(|s| decode_path(&s)),
        favorite: row.get(12)?,
        play_count: row.get(13)?,
        added_at: row.get(14)?,
        last_played: row.get(15)?,
        details: serde_json::from_str(&row.get::<_, String>(16)?).unwrap_or_default(),
    })
}

fn read_json_setting<T: serde::de::DeserializeOwned + Default>(
    connection: &Connection,
    key: &str,
) -> Result<T> {
    let raw: Option<String> = connection
        .query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

/// The saved preferences, read before the library is open so that the window looks right from its
/// first frame. Falls back to the defaults, and never creates or changes the database.
pub fn saved_preferences(database: &Path) -> Preferences {
    let read = || -> Result<Preferences> {
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE;
        let connection = Connection::open_with_flags(database, flags)?;
        connection.busy_timeout(Duration::from_millis(50))?;
        read_json_setting(&connection, "preferences")
    };
    read().unwrap_or_default()
}

impl Library {
    pub fn open(path: &Path) -> Result<Self> {
        let mut connection =
            Connection::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL;")?;
        let version: i32 = connection.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < SCHEMA_VERSION {
            Self::migrate(&mut connection)?;
        }
        Ok(Self { connection })
    }

    fn migrate(connection: &mut Connection) -> Result<()> {
        // Ensure all base tables exist first.
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS songs (
                id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL UNIQUE, title TEXT NOT NULL,
                artist TEXT NOT NULL, album TEXT NOT NULL, album_artist TEXT NOT NULL,
                genre TEXT NOT NULL, year INTEGER, track INTEGER, disc INTEGER,
                duration REAL NOT NULL, cover TEXT, favorite INTEGER NOT NULL DEFAULT 0,
                play_count INTEGER NOT NULL DEFAULT 0, added_at INTEGER NOT NULL, last_played INTEGER,
                metadata TEXT NOT NULL DEFAULT '{}'
            );
            CREATE INDEX IF NOT EXISTS songs_artist ON songs(artist);
            CREATE INDEX IF NOT EXISTS songs_album ON songs(album_artist, album);
            CREATE TABLE IF NOT EXISTS roots(path TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS playlists(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS playlist_entries(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                song_id INTEGER NOT NULL REFERENCES songs(id) ON DELETE CASCADE,
                position INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS playlist_order ON playlist_entries(playlist_id,position);
            CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS artwork_overrides(key TEXT PRIMARY KEY,cover TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS listens(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                song_id INTEGER REFERENCES songs(id) ON DELETE SET NULL,
                title TEXT NOT NULL, artist TEXT NOT NULL, album TEXT NOT NULL, album_artist TEXT NOT NULL,
                started_at INTEGER NOT NULL, seconds REAL NOT NULL, counted INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS listens_song ON listens(song_id);
            CREATE INDEX IF NOT EXISTS listens_started ON listens(started_at);",
        )?;
        let columns = connection
            .prepare("PRAGMA table_info(songs)")?
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if !columns.iter().any(|name| name == "metadata") {
            connection.execute(
                "ALTER TABLE songs ADD COLUMN metadata TEXT NOT NULL DEFAULT '{}'",
                [],
            )?;
        }
        // Upgrade legacy tables created without AUTOINCREMENT so deleted song/playlist IDs are
        // never recycled into saved queue sessions or artwork overrides (CORE-001).
        let songs_sql: String = connection
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='table' AND name='songs'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_default();
        let playlists_sql: String = connection
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='table' AND name='playlists'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_default();
        let needs_songs = !songs_sql.to_ascii_uppercase().contains("AUTOINCREMENT");
        let needs_playlists = !playlists_sql.to_ascii_uppercase().contains("AUTOINCREMENT");
        if needs_songs || needs_playlists {
            connection.execute_batch("PRAGMA foreign_keys=OFF;")?;
            let migrate_result = (|| -> Result<()> {
                let tx = connection.transaction()?;
                if needs_songs {
                    tx.execute_batch(
                        "CREATE TABLE songs_new (
                            id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL UNIQUE, title TEXT NOT NULL,
                            artist TEXT NOT NULL, album TEXT NOT NULL, album_artist TEXT NOT NULL,
                            genre TEXT NOT NULL, year INTEGER, track INTEGER, disc INTEGER,
                            duration REAL NOT NULL, cover TEXT, favorite INTEGER NOT NULL DEFAULT 0,
                            play_count INTEGER NOT NULL DEFAULT 0, added_at INTEGER NOT NULL, last_played INTEGER,
                            metadata TEXT NOT NULL DEFAULT '{}'
                        );
                        INSERT INTO songs_new(id,path,title,artist,album,album_artist,genre,year,track,disc,duration,cover,favorite,play_count,added_at,last_played,metadata)
                        SELECT id,path,title,artist,album,album_artist,genre,year,track,disc,duration,cover,favorite,play_count,added_at,last_played,metadata FROM songs;
                        DROP TABLE songs;
                        ALTER TABLE songs_new RENAME TO songs;
                        CREATE INDEX IF NOT EXISTS songs_artist ON songs(artist);
                        CREATE INDEX IF NOT EXISTS songs_album ON songs(album_artist, album);",
                    )?;
                }
                if needs_playlists {
                    tx.execute_batch(
                        "CREATE TABLE playlists_new (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL);
                        INSERT INTO playlists_new(id, name) SELECT id, name FROM playlists;
                        DROP TABLE playlists;
                        ALTER TABLE playlists_new RENAME TO playlists;",
                    )?;
                }
                tx.execute_batch(&format!("PRAGMA user_version={SCHEMA_VERSION};"))?;
                tx.commit()?;
                Ok(())
            })();
            let _ = connection.execute_batch("PRAGMA foreign_keys=ON;");
            migrate_result?;
        } else {
            connection.execute_batch(&format!("PRAGMA user_version={SCHEMA_VERSION};"))?;
        }
        Ok(())
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let mut snapshot = self.full_snapshot()?;
        let filter = snapshot.preferences.filter();
        snapshot.songs.retain(|s| filter.includes(s));
        Ok(snapshot)
    }

    pub fn preferences(&self) -> Result<Preferences> {
        let mut preferences: Preferences = read_json_setting(&self.connection, "preferences")?;
        preferences.adopt_older_sorts();
        Ok(preferences)
    }

    pub fn get_song(&self, id: i64) -> Result<Option<Song>> {
        Ok(self
            .connection
            .query_row(
                &format!("SELECT {SONG_COLUMNS} FROM songs WHERE id=?"),
                [id],
                song_from_row,
            )
            .optional()?)
    }

    pub fn full_snapshot(&self) -> Result<Snapshot> {
        self.snapshot_with(self.songs()?)
    }

    fn songs(&self) -> Result<Vec<Arc<Song>>> {
        Ok(self
            .connection
            .prepare(&format!(
                "SELECT {SONG_COLUMNS} FROM songs ORDER BY title COLLATE NOCASE,artist COLLATE NOCASE,id"
            ))?
            .query_map([], |row| song_from_row(row).map(Arc::new))?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Read everything except songs, which the caller already holds.
    pub(crate) fn snapshot_with(&self, songs: Vec<Arc<Song>>) -> Result<Snapshot> {
        let roots = self
            .connection
            .prepare("SELECT path FROM roots ORDER BY path")?
            .query_map([], |r| Ok(decode_path(&r.get::<_, String>(0)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut playlists = self
            .connection
            .prepare("SELECT id,name FROM playlists ORDER BY name COLLATE NOCASE,id")?
            .query_map([], |r| {
                Ok(Playlist {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    entries: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        // Fetch all playlist entries in a single query instead of N+1 queries.
        let mut entries_by_playlist: HashMap<i64, Vec<PlaylistEntry>> = HashMap::new();
        {
            let mut stmt = self.connection.prepare(
                "SELECT playlist_id,id,song_id FROM playlist_entries ORDER BY playlist_id,position,id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    PlaylistEntry {
                        id: r.get(1)?,
                        song_id: r.get(2)?,
                    },
                ))
            })?;
            for row in rows {
                let (playlist_id, entry) = row?;
                entries_by_playlist
                    .entry(playlist_id)
                    .or_default()
                    .push(entry);
            }
        }
        for pl in &mut playlists {
            if let Some(entries) = entries_by_playlist.remove(&pl.id) {
                pl.entries = entries;
            }
        }
        let preferences = self.preferences()?;
        let mut session: QueueState = read_json_setting(&self.connection, "session")?;
        if let Some(position) = read_json_setting(&self.connection, "session_position")? {
            session.position = position;
        }
        Ok(Snapshot {
            artwork: self
                .connection
                .prepare("SELECT key,cover FROM artwork_overrides")?
                .query_map([], |r| {
                    Ok((r.get::<_, String>(0)?, decode_path(&r.get::<_, String>(1)?)))
                })?
                .collect::<rusqlite::Result<_>>()?,
            songs,
            roots,
            playlists,
            preferences,
            session,
            overview: Default::default(),
        })
    }

    pub fn set_artwork(&mut self, key: &str, cover: Option<&Path>) -> Result<()> {
        if let Some(path) = cover {
            if let Some(playlist_id) = key
                .strip_prefix("playlist:")
                .and_then(|s| s.parse::<i64>().ok())
            {
                let exists: bool = self.connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM playlists WHERE id=?)",
                    [playlist_id],
                    |r| r.get(0),
                )?;
                if !exists {
                    bail!("Playlist no longer exists");
                }
            }
            self.connection.execute(
                "INSERT INTO artwork_overrides(key,cover) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET cover=excluded.cover",
                params![key, encode_path(path)],
            )?;
        } else {
            self.connection
                .execute("DELETE FROM artwork_overrides WHERE key=?", [key])?;
        }
        Ok(())
    }

    pub fn import_playlist(&mut self, name: &str, songs: &[Song]) -> Result<i64> {
        let name = valid_name(name)?;
        // File reads complete before the transaction; insertion and entry order commit together.
        let tx = self.connection.transaction()?;
        tx.execute("INSERT INTO playlists(name) VALUES(?)", [name])?;
        let id = tx.last_insert_rowid();
        for (position, song) in songs.iter().enumerate() {
            let encoded = encode_path(&song.path);
            tx.execute(
                "INSERT OR IGNORE INTO songs(path,title,artist,album,album_artist,genre,year,track,disc,duration,cover,added_at,metadata) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    encoded,
                    song.title,
                    song.artist,
                    song.album,
                    song.album_artist,
                    song.genre,
                    song.year,
                    song.track,
                    song.disc,
                    song.duration,
                    song.cover.as_deref().map(encode_path),
                    now(),
                    serde_json::to_string(&song.details)?
                ],
            )?;
            tx.execute(
                "INSERT INTO playlist_entries(playlist_id,song_id,position) SELECT ?,id,? FROM songs WHERE path=?",
                params![id, position as i64, encoded],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn watch_config(&self) -> Result<(Vec<PathBuf>, bool, Vec<PathBuf>)> {
        let roots = self
            .connection
            .prepare("SELECT path FROM roots ORDER BY path")?
            .query_map([], |r| Ok(decode_path(&r.get::<_, String>(0)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let preferences: Preferences = read_json_setting(&self.connection, "preferences")?;
        Ok((
            roots,
            preferences.watch_folders,
            preferences.excluded_folders,
        ))
    }

    pub fn add_root(&mut self, root: &Path) -> Result<()> {
        if !root.is_dir() {
            bail!("Music folder does not exist: {}", root.display());
        }
        let root = dunce::canonicalize(root)?;
        self.connection.execute(
            "INSERT OR IGNORE INTO roots(path) VALUES(?)",
            [encode_path(&root)],
        )?;
        Ok(())
    }

    pub fn remove_root(&mut self, root: &Path) -> Result<()> {
        let roots: Vec<PathBuf> = self
            .connection
            .prepare("SELECT path FROM roots")?
            .query_map([], |r| Ok(decode_path(&r.get::<_, String>(0)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let remaining: Vec<_> = roots.iter().filter(|p| p.as_path() != root).collect();
        let existing: Vec<(i64, PathBuf)> = self
            .connection
            .prepare("SELECT id,path FROM songs")?
            .query_map([], |r| {
                Ok((r.get(0)?, decode_path(&r.get::<_, String>(1)?)))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let tx = self.connection.transaction()?;
        tx.execute("DELETE FROM roots WHERE path=?", [encode_path(root)])?;
        for (id, path) in existing {
            if path_starts_with(&path, root)
                && !remaining.iter().any(|p| path_starts_with(&path, p))
            {
                tx.execute("DELETE FROM songs WHERE id=?", [id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn apply_scan(
        &mut self,
        root: &Path,
        songs: &[Song],
        seen: &HashSet<PathBuf>,
        prune: bool,
    ) -> Result<()> {
        let old: Vec<(i64, PathBuf)> = if prune {
            self.connection
                .prepare("SELECT id,path FROM songs")?
                .query_map([], |r| {
                    Ok((r.get(0)?, decode_path(&r.get::<_, String>(1)?)))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        } else {
            Vec::new()
        };
        let tx = self.connection.transaction()?;
        for s in songs {
            tx.execute(
                "INSERT INTO songs(path,title,artist,album,album_artist,genre,year,track,disc,duration,cover,added_at,metadata)
                VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
                ON CONFLICT(path) DO UPDATE SET title=excluded.title,artist=excluded.artist,album=excluded.album,
                album_artist=excluded.album_artist,genre=excluded.genre,year=excluded.year,track=excluded.track,
                disc=excluded.disc,duration=excluded.duration,cover=excluded.cover,metadata=excluded.metadata",
                params![
                    encode_path(&s.path),
                    s.title,
                    s.artist,
                    s.album,
                    s.album_artist,
                    s.genre,
                    s.year,
                    s.track,
                    s.disc,
                    s.duration,
                    s.cover.as_deref().map(encode_path),
                    now(),
                    serde_json::to_string(&s.details)?
                ],
            )?;
        }
        for (id, path) in old {
            if path_starts_with(&path, root) && !seen.contains(&path) {
                tx.execute("DELETE FROM songs WHERE id=?", [id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_favorites(&mut self, ids: &[i64], value: bool) -> Result<()> {
        let tx = self.connection.transaction()?;
        for id in ids {
            tx.execute("UPDATE songs SET favorite=? WHERE id=?", params![value, id])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn add_many_to_playlist(&mut self, playlist: i64, songs: &[i64]) -> Result<()> {
        let tx = self.connection.transaction()?;
        for song in songs {
            tx.execute(
                "INSERT INTO playlist_entries(playlist_id,song_id,position) VALUES(?1,?2,(SELECT COALESCE(MAX(position)+1,0) FROM playlist_entries WHERE playlist_id=?1))",
                params![playlist, song],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn favorite(&mut self, id: i64) -> Result<()> {
        if self
            .connection
            .execute("UPDATE songs SET favorite=NOT favorite WHERE id=?", [id])?
            == 0
        {
            bail!("Song no longer exists");
        }
        Ok(())
    }

    pub fn played(&mut self, id: i64) -> Result<()> {
        self.connection.execute(
            "UPDATE songs SET play_count=play_count+1,last_played=? WHERE id=?",
            params![now(), id],
        )?;
        Ok(())
    }

    pub fn save_preferences(&mut self, prefs: &Preferences) -> Result<()> {
        let sanitized = prefs.clone().sanitized();
        self.connection.execute(
            "INSERT INTO settings(key,value) VALUES('preferences',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [serde_json::to_string(&sanitized)?],
        )?;
        Ok(())
    }

    pub fn save_session(&mut self, session: &QueueState) -> Result<()> {
        let tx = self.connection.transaction()?;
        write_session(&tx, session)?;
        tx.commit()?;
        Ok(())
    }

    /// Remember how far the current track has played without rewriting the whole queue.
    pub fn save_position(&mut self, position: f64) -> Result<()> {
        let position = if position.is_finite() {
            position.max(0.)
        } else {
            0.
        };
        self.connection.execute(
            "INSERT INTO settings(key,value) VALUES('session_position',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [serde_json::to_string(&position)?],
        )?;
        Ok(())
    }

    /// Persist session and preferences atomically during ordered shutdown (CORE-005).
    pub fn save_shutdown_state(&mut self, session: &QueueState, prefs: &Preferences) -> Result<()> {
        let sanitized = prefs.clone().sanitized();
        let tx = self.connection.transaction()?;
        write_session(&tx, session)?;
        tx.execute(
            "INSERT INTO settings(key,value) VALUES('preferences',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [serde_json::to_string(&sanitized)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn reset(&mut self, remove_folders: bool) -> Result<()> {
        let tx = self.connection.transaction()?;
        tx.execute_batch("DELETE FROM listens; DELETE FROM playlist_entries; DELETE FROM playlists; DELETE FROM artwork_overrides; DELETE FROM songs; DELETE FROM settings WHERE key IN ('session','session_position');")?;
        if remove_folders {
            tx.execute("DELETE FROM roots", [])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn replace_root(&mut self, old: &Path, new: &Path) -> Result<()> {
        if !new.is_dir() {
            bail!("Music folder does not exist: {}", new.display());
        }
        let new = dunce::canonicalize(new)?;
        let snapshot = self.full_snapshot()?;
        if !snapshot.roots.iter().any(|r| r == old) {
            bail!("Folder no longer exists in your library");
        }
        if old == new {
            return Ok(());
        }
        let mut updated_prefs = snapshot.preferences.clone();
        let mut prefs_changed = false;
        for folder in &mut updated_prefs.excluded_folders {
            if let Ok(rel) = folder.strip_prefix(old) {
                *folder = new.join(rel);
                prefs_changed = true;
            }
        }
        let remapped_offsets = updated_prefs
            .lyric_offsets
            .into_iter()
            .map(|(path, offset)| {
                if let Ok(rel) = path.strip_prefix(old) {
                    prefs_changed = true;
                    (new.join(rel), offset)
                } else {
                    (path, offset)
                }
            })
            .collect();
        updated_prefs.lyric_offsets = remapped_offsets;
        let tx = self.connection.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO roots(path) VALUES(?)",
            [encode_path(&new)],
        )?;
        tx.execute("DELETE FROM roots WHERE path=?", [encode_path(old)])?;
        for song in snapshot.songs {
            if let Ok(relative) = song.path.strip_prefix(old) {
                let replacement = new.join(relative);
                // Check symlink_metadata (matching WalkDir::follow_links(false)) so symlinks are
                // not kept only to be pruned by the immediately following scan.
                if std::fs::symlink_metadata(&replacement)
                    .is_ok_and(|meta| meta.file_type().is_file())
                {
                    if destination_conflict(&tx, &replacement, song.id)? {
                        bail!(
                            "The destination already contains tracks in your library. Add it as a folder and remove the old folder instead."
                        );
                    }
                    // Preserve cached metadata so ReplaceFolder without immediate scan keeps tags/lyrics.
                    tx.execute(
                        "UPDATE songs SET path=? WHERE id=?",
                        params![encode_path(&replacement), song.id],
                    )?;
                } else if !snapshot
                    .roots
                    .iter()
                    .any(|r| r != old && path_starts_with(&song.path, r))
                {
                    tx.execute("DELETE FROM songs WHERE id=?", [song.id])?;
                }
            }
        }
        if prefs_changed {
            let sanitized = updated_prefs.sanitized();
            tx.execute(
                "INSERT INTO settings(key,value) VALUES('preferences',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [serde_json::to_string(&sanitized)?],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn create_playlist(&mut self, name: &str) -> Result<i64> {
        let name = valid_name(name)?;
        self.connection
            .execute("INSERT INTO playlists(name) VALUES(?)", [name])?;
        Ok(self.connection.last_insert_rowid())
    }

    /// Create a playlist holding `songs` in order. Tracks that no longer exist are left out.
    pub fn create_playlist_with(
        &mut self,
        name: &str,
        songs: &[i64],
        cover: Option<&Path>,
    ) -> Result<i64> {
        let name = valid_name(name)?;
        let tx = self.connection.transaction()?;
        tx.execute("INSERT INTO playlists(name) VALUES(?)", [name])?;
        let id = tx.last_insert_rowid();
        for (position, song) in songs.iter().enumerate() {
            tx.execute(
                "INSERT INTO playlist_entries(playlist_id,song_id,position) SELECT ?1,id,?2 FROM songs WHERE id=?3",
                params![id, position as i64, song],
            )?;
        }
        if let Some(cover) = cover {
            tx.execute(
                "INSERT INTO artwork_overrides(key,cover) VALUES(?,?)",
                params![format!("playlist:{id}"), encode_path(cover)],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// Put a track back at an index within a playlist.
    pub fn insert_entry(&mut self, playlist: i64, song: i64, index: usize) -> Result<()> {
        let tx = self.connection.transaction()?;
        let mut entries = tx
            .prepare("SELECT id FROM playlist_entries WHERE playlist_id=? ORDER BY position,id")?
            .query_map([playlist], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        tx.execute(
            "INSERT INTO playlist_entries(playlist_id,song_id,position) VALUES(?,?,?)",
            params![playlist, song, entries.len() as i64],
        )?;
        entries.insert(index.min(entries.len()), tx.last_insert_rowid());
        write_positions(&tx, &entries)?;
        tx.commit()?;
        Ok(())
    }

    pub fn rename_playlist(&mut self, id: i64, name: &str) -> Result<()> {
        let name = valid_name(name)?;
        if self
            .connection
            .execute("UPDATE playlists SET name=? WHERE id=?", params![name, id])?
            == 0
        {
            bail!("Playlist no longer exists");
        }
        Ok(())
    }

    pub fn delete_playlist(&mut self, id: i64) -> Result<()> {
        let tx = self.connection.transaction()?;
        tx.execute(
            "DELETE FROM artwork_overrides WHERE key=?",
            [format!("playlist:{id}")],
        )?;
        tx.execute("DELETE FROM playlists WHERE id=?", [id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn add_to_playlist(&mut self, playlist: i64, song: i64) -> Result<()> {
        self.connection.execute(
            "INSERT INTO playlist_entries(playlist_id,song_id,position)
            VALUES(?1,?2,(SELECT COALESCE(MAX(position)+1,0) FROM playlist_entries WHERE playlist_id=?1))",
            params![playlist, song],
        )?;
        Ok(())
    }

    pub fn remove_entry(&mut self, entry: i64) -> Result<()> {
        self.connection
            .execute("DELETE FROM playlist_entries WHERE id=?", [entry])?;
        Ok(())
    }

    pub fn move_entry(&mut self, playlist: i64, entry: i64, delta: isize) -> Result<()> {
        let mut entries = self
            .connection
            .prepare("SELECT id FROM playlist_entries WHERE playlist_id=? ORDER BY position,id")?
            .query_map([playlist], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if let Some(index) = entries.iter().position(|id| *id == entry) {
            let target = index.saturating_add_signed(delta).min(entries.len() - 1);
            let moved = entries.remove(index);
            entries.insert(target, moved);
            let tx = self.connection.transaction()?;
            write_positions(&tx, &entries)?;
            tx.commit()?;
        }
        Ok(())
    }
}

fn write_positions(connection: &Connection, entries: &[i64]) -> Result<()> {
    for (position, id) in entries.iter().enumerate() {
        connection.execute(
            "UPDATE playlist_entries SET position=? WHERE id=?",
            params![position as i64, id],
        )?;
    }
    Ok(())
}

/// Save the queue and drop any newer standalone position, which it now includes.
fn write_session(connection: &Connection, session: &QueueState) -> Result<()> {
    connection.execute(
        "INSERT INTO settings(key,value) VALUES('session',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        [serde_json::to_string(session)?],
    )?;
    connection.execute("DELETE FROM settings WHERE key='session_position'", [])?;
    Ok(())
}

fn valid_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        bail!("Enter a playlist name");
    }
    if name.chars().count() > 120 {
        bail!("Playlist names must be 120 characters or fewer");
    }
    Ok(name)
}

fn destination_conflict(connection: &Connection, path: &Path, id: i64) -> Result<bool> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM songs WHERE path=? AND id!=?)",
        params![encode_path(path), id],
        |r| r.get(0),
    )?)
}
