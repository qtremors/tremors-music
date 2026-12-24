// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use crate::model::{Song, TrackDetails};
use anyhow::{Context, Result, bail};
use lofty::{
    file::{AudioFile, TaggedFileExt},
    tag::Accessor,
};
use std::{
    borrow::Borrow,
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use walkdir::WalkDir;

pub const EXTENSIONS: &[&str] = &[
    "mp3", "mp2", "mp1", "mpa", "flac", "wav", "aif", "aiff", "aifc", "caf", "ogg", "oga", "opus",
    "m4a", "m4b", "mp4", "aac", "alac", "mka", "webm", "wv", "ape", "dsf", "dff", "cue",
];

#[derive(Clone, Debug, Default)]
pub struct ScanProgress {
    /// Audio files in the folder being scanned.
    pub total: usize,
    pub discovered: usize,
    pub imported: usize,
    pub skipped: usize,
    pub current: String,
}

pub struct ScanResult {
    pub songs: Vec<Song>,
    pub seen: HashSet<PathBuf>,
    pub warnings: Vec<String>,
    pub can_prune: bool,
    pub cancelled: bool,
}

pub fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| EXTENSIONS.contains(&s.to_ascii_lowercase().as_str()))
}

pub fn scan(
    root: &Path,
    covers: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(ScanProgress),
) -> Result<ScanResult> {
    scan_cached::<Song>(root, covers, cancel, &[], progress)
}

pub fn scan_cached<S: Borrow<Song>>(
    root: &Path,
    covers: &Path,
    cancel: &AtomicBool,
    existing: &[S],
    progress: impl FnMut(ScanProgress),
) -> Result<ScanResult> {
    scan_cached_filtered(
        root,
        covers,
        cancel,
        existing,
        &crate::settings::Preferences::default(),
        progress,
    )
}

pub fn scan_cached_filtered<S: Borrow<Song>>(
    root: &Path,
    covers: &Path,
    cancel: &AtomicBool,
    existing: &[S],
    preferences: &crate::settings::Preferences,
    progress: impl FnMut(ScanProgress),
) -> Result<ScanResult> {
    let mut songs = Vec::new();
    let mut result = scan_batched(
        root,
        covers,
        cancel,
        existing,
        preferences,
        progress,
        |batch| {
            songs.extend(batch);
            Ok(())
        },
    )?;
    result.songs = songs;
    Ok(result)
}

/// Tracks handed over together, so a cancelled scan keeps what it has read.
const BATCH_TRACKS: usize = 200;
const BATCH_INTERVAL: Duration = Duration::from_secs(2);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// Leave a core for the interface and playback, and avoid flooding slow disks with requests.
fn reader_count(files: usize) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    cores.saturating_sub(1).clamp(1, 6).min(files.max(1))
}

/// Malformed files can hit bugs in format libraries. Report them like any other unreadable file.
pub(crate) fn read_song_safely(path: &Path, covers: &Path) -> Result<Song> {
    std::panic::catch_unwind(|| read_song(path, covers))
        .unwrap_or_else(|_| bail!("Could not read this file"))
}

/// Scan one root and hand new or changed tracks to `save` in batches. The returned result holds no
/// songs. Unchanged files are skipped without reading their tags, and the rest are read in parallel.
pub fn scan_batched<S: Borrow<Song>>(
    root: &Path,
    covers: &Path,
    cancel: &AtomicBool,
    existing: &[S],
    preferences: &crate::settings::Preferences,
    mut progress: impl FnMut(ScanProgress),
    mut save: impl FnMut(Vec<Song>) -> Result<()>,
) -> Result<ScanResult> {
    let existing: HashMap<_, _> = existing
        .iter()
        .map(|s| s.borrow())
        .map(|s: &Song| (s.path.as_path(), s))
        .collect();
    if !root.is_dir() {
        bail!("Music folder is unavailable: {}", root.display());
    }
    let mut result = ScanResult {
        songs: Vec::new(),
        seen: existing
            .values()
            .filter(|s| preferences.is_path_excluded(&s.path))
            .map(|s| s.path.clone())
            .collect(),
        warnings: Vec::new(),
        can_prune: true,
        cancelled: false,
    };
    let filter = preferences.filter();
    let mut status = ScanProgress::default();
    let mut dir_art_cache: HashMap<PathBuf, u64> = HashMap::new();
    let mut regular_files = Vec::new();
    let mut cue_files = Vec::new();
    let mut batch = Vec::new();
    let mut last_progress = Instant::now();

    for entry in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| !filter.excludes(entry.path()))
    {
        if cancel.load(Ordering::Relaxed) {
            result.cancelled = true;
            break;
        }
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                result.can_prune = false;
                if result.warnings.len() < 20 {
                    result.warnings.push(e.to_string());
                }
                continue;
            }
        };
        if !entry.file_type().is_file() || !supported(entry.path()) {
            continue;
        }
        let path = entry.path().to_path_buf();
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("cue"))
        {
            cue_files.push(path);
        } else {
            regular_files.push(path);
        }
    }

    status.total = regular_files.len();
    // Parse CUE sheets first so single-file monolithic backing albums are represented by their CUE tracks.
    let mut cue_backed_files: HashSet<PathBuf> = HashSet::new();
    for cue_path in cue_files {
        if cancel.load(Ordering::Relaxed) {
            result.cancelled = true;
            break;
        }
        match read_cue_songs(&cue_path, covers, &existing, &mut dir_art_cache) {
            Ok((tracks, backing_files, skipped_count)) => {
                for backing in backing_files {
                    let canon = dunce::canonicalize(&backing).unwrap_or(backing);
                    cue_backed_files.insert(canon);
                }
                status.total += tracks.len();
                status.discovered += tracks.len();
                status.skipped += skipped_count;
                for song in tracks {
                    result.seen.insert(song.path.clone());
                    status.current = song.title.clone();
                    if !existing.contains_key(song.path.as_path())
                        || song.details.modified_ns
                            != existing
                                .get(song.path.as_path())
                                .map_or(0, |e| e.details.modified_ns)
                    {
                        batch.push(song);
                        status.imported += 1;
                    }
                }
            }
            Err(e) => {
                if result.warnings.len() < 20 {
                    result
                        .warnings
                        .push(format!("{}: {e:#}", cue_path.display()));
                }
            }
        }
    }

    let mut changed = Vec::new();
    for path in regular_files {
        if cancel.load(Ordering::Relaxed) {
            result.cancelled = true;
            break;
        }
        if !cue_backed_files.is_empty() {
            let canon = dunce::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if cue_backed_files.contains(&canon) {
                status.total -= 1;
                continue;
            }
        }
        result.seen.insert(path.clone());
        let art_stamp = path
            .parent()
            .map(|dir| {
                *dir_art_cache
                    .entry(dir.to_path_buf())
                    .or_insert_with(|| folder_art_stamp_in(dir))
            })
            .unwrap_or(0);
        let unchanged = existing.get(path.as_path()).is_some_and(|s| {
            let (size, modified, sidecar) = fingerprint(&path);
            s.details.file_size == size
                && modified > 0
                && s.details.modified_ns == modified
                && s.details.sidecar_modified_ns == sidecar
                && s.details.folder_art_stamp == art_stamp
                && s.cover.as_ref().is_none_or(|p| is_valid_cached_cover(p))
        });
        if !unchanged {
            changed.push(path);
            continue;
        }
        status.discovered += 1;
        status.skipped += 1;
        if last_progress.elapsed() >= PROGRESS_INTERVAL {
            status.current = file_label(&path);
            progress(status.clone());
            last_progress = Instant::now();
        }
    }

    if !result.cancelled && !changed.is_empty() {
        let next = AtomicUsize::new(0);
        let stop = AtomicBool::new(false);
        let readers = reader_count(changed.len());
        let (tx, rx) = mpsc::sync_channel(readers * 4);
        let mut read = 0;
        let mut last_batch = Instant::now();
        std::thread::scope(|scope| -> Result<()> {
            for _ in 0..readers {
                let tx = tx.clone();
                let (next, stop, changed) = (&next, &stop, &changed);
                scope.spawn(move || {
                    while !cancel.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
                        let Some(path) = changed.get(next.fetch_add(1, Ordering::Relaxed)) else {
                            break;
                        };
                        if tx.send((path, read_song_safely(path, covers))).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(tx);
            // Dropping the receiver on an early return releases readers blocked on a full channel.
            for (path, song) in rx {
                read += 1;
                status.discovered += 1;
                match song {
                    Ok(song) => {
                        batch.push(song);
                        status.imported += 1;
                    }
                    Err(e) => {
                        status.skipped += 1;
                        if result.warnings.len() < 20 {
                            result.warnings.push(format!("{}: {e:#}", path.display()));
                        }
                    }
                }
                if last_progress.elapsed() >= PROGRESS_INTERVAL {
                    status.current = file_label(path);
                    progress(status.clone());
                    last_progress = Instant::now();
                }
                if batch.len() >= BATCH_TRACKS || last_batch.elapsed() >= BATCH_INTERVAL {
                    if let Err(e) = save(std::mem::take(&mut batch)) {
                        stop.store(true, Ordering::Relaxed);
                        return Err(e);
                    }
                    last_batch = Instant::now();
                }
            }
            Ok(())
        })?;
        result.cancelled = read < changed.len();
    }
    if !batch.is_empty() {
        save(batch)?;
    }
    progress(status);
    Ok(result)
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// The tracks of one CUE sheet, without comparing them to the library.
pub(crate) fn read_cue_sheet(cue_path: &Path, covers: &Path) -> Result<Vec<Song>> {
    read_cue_songs(cue_path, covers, &HashMap::new(), &mut HashMap::new())
        .map(|(songs, _, _)| songs)
}

fn read_cue_songs(
    cue_path: &Path,
    covers: &Path,
    existing: &HashMap<&Path, &Song>,
    dir_art_cache: &mut HashMap<PathBuf, u64>,
) -> Result<(Vec<Song>, Vec<PathBuf>, usize)> {
    let sheet = crate::cue::parse_cue_file(cue_path)?;
    let (cue_size, cue_mod, _) = fingerprint(cue_path);
    let art_stamp = cue_path
        .parent()
        .map(|dir| {
            *dir_art_cache
                .entry(dir.to_path_buf())
                .or_insert_with(|| folder_art_stamp_in(dir))
        })
        .unwrap_or(0);

    let mut backing_files = Vec::new();
    let mut backing_props = HashMap::new();
    let mut backing_covers = HashMap::new();
    for track in &sheet.tracks {
        if !backing_props.contains_key(&track.audio_file) {
            backing_files.push(track.audio_file.clone());
            let info = crate::playback::decoder::probe_audio_info(&track.audio_file)?;
            let cover = extract_cover_for_audio(&track.audio_file, covers);
            backing_props.insert(track.audio_file.clone(), info);
            backing_covers.insert(track.audio_file.clone(), cover);
        }
    }

    let mut songs = Vec::with_capacity(sheet.tracks.len());
    let mut skipped = 0usize;
    for track in &sheet.tracks {
        let vpath = crate::cue::virtual_track_path(cue_path, track.number);
        let (_, audio_mod, _) = fingerprint(&track.audio_file);
        let combined_mod = cue_mod ^ audio_mod.rotate_left(7);
        if existing.get(vpath.as_path()).is_some_and(|s| {
            s.details.file_size == cue_size
                && combined_mod > 0
                && s.details.modified_ns == combined_mod
                && s.details.folder_art_stamp == art_stamp
                && s.cover.as_ref().is_none_or(|p| is_valid_cached_cover(p))
        }) {
            skipped += 1;
            songs.push((*existing.get(vpath.as_path()).unwrap()).clone());
            continue;
        }
        let info = &backing_props[&track.audio_file];
        let total_file_dur = info.duration_secs.unwrap_or(0.0);
        let duration = match track.end_secs {
            Some(end) => (end - track.start_secs).max(0.0),
            None => (total_file_dur - track.start_secs).max(0.0),
        };
        let mut tags = std::collections::BTreeMap::new();
        if let Some(isrc) = &track.isrc {
            tags.insert("ISRC".into(), isrc.clone());
        }
        if !track.composer.is_empty() {
            tags.insert("Composer".into(), track.composer.clone());
        }
        if let Some(ag) = &sheet.replaygain_album_gain {
            tags.insert("ReplayGain album".into(), ag.clone());
        }
        if let Some(ap) = &sheet.replaygain_album_peak {
            tags.insert("ReplayGain album peak".into(), ap.clone());
        }
        let details = TrackDetails {
            file_size: cue_size,
            modified_ns: combined_mod,
            sidecar_modified_ns: 0,
            folder_art_stamp: art_stamp,
            bitrate: info.bitrate_kbps,
            sample_rate: Some(info.sample_rate),
            channels: Some(info.channels as u8),
            bit_depth: info.bit_depth,
            format: format!("{} · CUE", info.codec),
            lyrics: String::new(),
            tags,
            composer: track.composer.clone(),
            label: String::new(),
            catalog_number: sheet.catalog.clone().unwrap_or_default(),
            is_dsd: info.is_dsd,
            dsd_rate: info.dsd_rate,
            cue_audio_path: Some(track.audio_file.clone()),
            cue_start_secs: Some(track.start_secs),
            cue_end_secs: track.end_secs,
        };
        songs.push(Song {
            path: vpath,
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: sheet.album.clone(),
            album_artist: sheet.album_artist.clone(),
            genre: sheet.genre.clone(),
            year: sheet.year,
            track: Some(track.number),
            disc: sheet.disc,
            duration,
            cover: backing_covers.get(&track.audio_file).cloned().flatten(),
            details,
            ..Song::default()
        });
    }
    Ok((songs, backing_files, skipped))
}

fn extract_cover_for_audio(path: &Path, covers: &Path) -> Option<PathBuf> {
    if let Ok(tagged) = lofty::read_from_path(path) {
        let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
        if let Some(cover) = tag
            .and_then(|t| {
                t.pictures()
                    .iter()
                    .find(|p| p.pic_type() == lofty::picture::PictureType::CoverFront)
                    .or_else(|| t.pictures().first())
            })
            .and_then(|pic| cache_cover(pic.data(), covers).ok())
        {
            return Some(cover);
        }
    }
    folder_art(path)
        .and_then(|art| read_bounded_art(&art))
        .and_then(|bytes| cache_cover(&bytes, covers).ok())
}

fn join_tag_values(tag: &lofty::tag::Tag, key: lofty::tag::ItemKey) -> Option<String> {
    let mut values = Vec::new();
    for item in tag.get_items(key) {
        if let Some(text) = item.value().text() {
            let trimmed = text.trim();
            if !trimmed.is_empty()
                && !values
                    .iter()
                    .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
            {
                values.push(trimmed.to_owned());
            }
        }
    }
    if values.is_empty() {
        None
    } else {
        Some(values.join("; "))
    }
}

pub fn read_song(path: &Path, covers: &Path) -> Result<Song> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    // Handle DSD (.dsf / .dff) directly via our pure-Rust DSD parser + optional embedded ID3v2.
    if matches!(ext.as_str(), "dsf" | "dff") {
        return read_dsd_song(path, covers);
    }

    let tagged = lofty::read_from_path(path);
    let tagged = match tagged {
        Ok(t) => Some(t),
        Err(err) => {
            // Fall back to universal decoder probe for containers Lofty doesn't index (MKA/WebM/CAF/etc.).
            if matches!(
                ext.as_str(),
                "mka" | "webm" | "caf" | "mp1" | "mp2" | "mpa" | "m4b" | "aifc" | "oga"
            ) {
                None
            } else {
                return Err(err).with_context(|| "Could not read audio metadata");
            }
        }
    };

    let probed = crate::playback::decoder::probe_audio_info(path).ok();
    let tag = tagged.as_ref().and_then(|tf| {
        (tf.file_type() == lofty::file::FileType::Wav)
            .then(|| tf.tag(lofty::tag::TagType::Id3v2))
            .flatten()
            .or_else(|| tf.primary_tag())
            .or_else(|| tf.first_tag())
    });

    let title = tag
        .and_then(|t| t.title())
        .map(|s| s.into_owned())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
    let artist = tag
        .and_then(|t| join_tag_values(t, lofty::tag::ItemKey::TrackArtist))
        .or_else(|| {
            tag.and_then(|t| t.artist())
                .map(|s| s.into_owned())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| "Unknown Artist".into());
    let album = tag
        .and_then(|t| t.album())
        .map(|s| s.into_owned())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Unknown Album".into());
    let album_artist = tag
        .and_then(|t| join_tag_values(t, lofty::tag::ItemKey::AlbumArtist))
        .unwrap_or_else(|| artist.clone());
    let genre = tag
        .and_then(|t| join_tag_values(t, lofty::tag::ItemKey::Genre))
        .or_else(|| tag.and_then(|t| t.genre()).map(|s| s.into_owned()))
        .unwrap_or_default();
    let composer = tag
        .and_then(|t| join_tag_values(t, lofty::tag::ItemKey::Composer))
        .unwrap_or_default();
    let label = tag
        .and_then(|t| t.get_string(lofty::tag::ItemKey::Publisher))
        .unwrap_or_default()
        .to_owned();
    let catalog_number = tag
        .and_then(|t| t.get_string(lofty::tag::ItemKey::CatalogNumber))
        .unwrap_or_default()
        .to_owned();

    let cover = tag
        .and_then(|t| {
            t.pictures()
                .iter()
                .find(|p| p.pic_type() == lofty::picture::PictureType::CoverFront)
                .or_else(|| t.pictures().first())
        })
        .and_then(|pic| cache_cover(pic.data(), covers).ok())
        .or_else(|| {
            folder_art(path)
                .and_then(|art| read_bounded_art(&art))
                .and_then(|bytes| cache_cover(&bytes, covers).ok())
        });

    let duration = tagged
        .as_ref()
        .map(|tf| tf.properties().duration().as_secs_f64())
        .filter(|d| *d > 0.0)
        .or_else(|| probed.as_ref().and_then(|p| p.duration_secs))
        .unwrap_or(0.0);

    let (file_size, modified_ns, sidecar_modified_ns) = fingerprint(path);
    let embedded = tag
        .and_then(|t| {
            t.get_string(lofty::tag::ItemKey::Lyrics)
                .or_else(|| t.get_string(lofty::tag::ItemKey::UnsyncLyrics))
        })
        .unwrap_or_default();
    let synced = tag.and_then(embedded_synced_lyrics);
    let lyrics = ["lrc", "LRC", "ttml", "TTML", "txt", "TXT"]
        .into_iter()
        .find_map(|extension| {
            let sidecar = path.with_extension(extension);
            std::fs::metadata(&sidecar)
                .ok()
                .filter(|m| m.is_file() && m.len() <= 2_000_000)
                .and_then(|_| std::fs::read_to_string(&sidecar).ok())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| synced.unwrap_or_else(|| embedded.to_owned()));

    let mut tags = std::collections::BTreeMap::new();
    if let Some(tag) = tag {
        for (name, key) in [
            ("Composer", lofty::tag::ItemKey::Composer),
            ("Conductor", lofty::tag::ItemKey::Conductor),
            ("Lyricist", lofty::tag::ItemKey::Lyricist),
            ("Publisher", lofty::tag::ItemKey::Publisher),
            ("Catalog #", lofty::tag::ItemKey::CatalogNumber),
            ("ISRC", lofty::tag::ItemKey::Isrc),
            ("Comment", lofty::tag::ItemKey::Comment),
            ("Language", lofty::tag::ItemKey::Language),
            ("Mood", lofty::tag::ItemKey::Mood),
            ("Key", lofty::tag::ItemKey::InitialKey),
            ("BPM", lofty::tag::ItemKey::Bpm),
            ("ReplayGain track", lofty::tag::ItemKey::ReplayGainTrackGain),
            ("ReplayGain peak", lofty::tag::ItemKey::ReplayGainTrackPeak),
            ("ReplayGain album", lofty::tag::ItemKey::ReplayGainAlbumGain),
            (
                "ReplayGain album peak",
                lofty::tag::ItemKey::ReplayGainAlbumPeak,
            ),
        ] {
            if let Some(value) = tag.get_string(key) {
                tags.insert(name.into(), value.into());
            }
        }
    }

    let props = tagged.as_ref().map(|tf| tf.properties());
    let bitrate = props
        .and_then(|p| p.audio_bitrate())
        .or_else(|| probed.as_ref().and_then(|p| p.bitrate_kbps));
    let sample_rate = props
        .and_then(|p| p.sample_rate())
        .or_else(|| probed.as_ref().map(|p| p.sample_rate));
    let channels = props
        .and_then(|p| p.channels())
        .or_else(|| probed.as_ref().map(|p| p.channels as u8));
    let bit_depth = props
        .and_then(|p| p.bit_depth())
        .or_else(|| probed.as_ref().and_then(|p| p.bit_depth));
    let format = probed
        .as_ref()
        .map(|p| p.codec.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            path.extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_uppercase()
        });

    Ok(Song {
        path: path.to_path_buf(),
        title,
        artist,
        album,
        album_artist,
        duration,
        cover,
        genre,
        year: tag
            .and_then(|t| {
                t.get_string(lofty::tag::ItemKey::RecordingDate)
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        t.get_string(lofty::tag::ItemKey::Year)
                            .filter(|s| !s.trim().is_empty())
                    })
            })
            .and_then(|s| s.trim().get(..4))
            .and_then(|s| s.parse().ok()),
        // MP3 writes a total without a number as "0/3".
        track: tag.and_then(|t| t.track()).filter(|&number| number > 0),
        disc: tag.and_then(|t| t.disk()).filter(|&number| number > 0),
        details: TrackDetails {
            file_size,
            modified_ns,
            sidecar_modified_ns,
            folder_art_stamp: folder_art_stamp(path),
            bitrate,
            sample_rate,
            channels,
            bit_depth,
            format,
            lyrics,
            tags,
            composer,
            label,
            catalog_number,
            is_dsd: false,
            dsd_rate: None,
            cue_audio_path: None,
            cue_start_secs: None,
            cue_end_secs: None,
        },
        ..Song::default()
    })
}

fn read_dsd_song(path: &Path, covers: &Path) -> Result<Song> {
    let info = crate::playback::dsd::probe_dsd(path)?;
    let id3_tag = crate::playback::dsd::read_dsd_id3_bytes(path, &info).and_then(|bytes| {
        let mut cursor = std::io::Cursor::new(bytes.as_slice());
        ape_decoder::read_id3v2(&mut cursor).ok().flatten()
    });
    let tag = id3_tag.as_ref();
    let title = tag
        .and_then(|t| t.title())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| info.dff_title.clone())
        .unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
    let artist = tag
        .and_then(|t| t.artist())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| info.dff_artist.clone())
        .unwrap_or_else(|| "Unknown Artist".into());
    let album = tag
        .and_then(|t| t.album())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Unknown Album".into());
    let id3_frame_text = |id: &str| -> Option<String> {
        let frame = tag?.frames.iter().find(|f| f.id == id)?;
        if frame.data.is_empty() {
            return None;
        }
        let text = match frame.data[0] {
            0 | 3 => String::from_utf8_lossy(&frame.data[1..]).into_owned(),
            _ => String::from_utf8_lossy(&frame.data[1..]).into_owned(),
        };
        let cleaned = text.trim_matches('\0').trim().to_owned();
        (!cleaned.is_empty()).then_some(cleaned)
    };
    let album_artist = id3_frame_text("TPE2").unwrap_or_else(|| artist.clone());
    let genre = tag.and_then(|t| t.genre()).unwrap_or_default();
    let composer = id3_frame_text("TCOM").unwrap_or_default();
    let cover = folder_art(path)
        .and_then(|art| read_bounded_art(&art))
        .and_then(|bytes| cache_cover(&bytes, covers).ok());
    let (file_size, modified_ns, sidecar_modified_ns) = fingerprint(path);
    let bitrate = Some(((info.dsd_rate as u64 * u64::from(info.channels)) / 1000) as u32);
    Ok(Song {
        path: path.to_path_buf(),
        title,
        artist,
        album,
        album_artist,
        genre,
        year: tag
            .and_then(|t| t.year())
            .and_then(|s| s.trim().get(..4).and_then(|y| y.parse().ok())),
        track: tag
            .and_then(|t| t.track())
            .and_then(|s| s.split('/').next().and_then(|n| n.trim().parse().ok())),
        disc: None,
        duration: info.duration_secs,
        cover,
        details: TrackDetails {
            file_size,
            modified_ns,
            sidecar_modified_ns,
            folder_art_stamp: folder_art_stamp(path),
            bitrate,
            sample_rate: Some(info.pcm_rate),
            channels: Some(info.channels as u8),
            bit_depth: Some(1),
            format: info.dsd_label(),
            lyrics: String::new(),
            tags: Default::default(),
            composer,
            label: String::new(),
            catalog_number: String::new(),
            is_dsd: true,
            dsd_rate: Some(info.dsd_rate),
            cue_audio_path: None,
            cue_start_secs: None,
            cue_end_secs: None,
        },
        ..Song::default()
    })
}

/// Fast integrity check for cached PNG covers: verifies PNG header, dimensions, and IEND trailer
/// so truncated/corrupt cache files are regenerated on rescan.
pub(crate) fn is_valid_cached_cover(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(len) = file.metadata().map(|m| m.len()) else {
        return false;
    };
    if len < 33 {
        return false;
    }
    let mut header = [0u8; 8];
    if file.read_exact(&mut header).is_err() || header != *b"\x89PNG\r\n\x1a\n" {
        return false;
    }
    let mut trailer = [0u8; 12];
    if file.seek(SeekFrom::End(-12)).is_err()
        || file.read_exact(&mut trailer).is_err()
        || trailer != *b"\x00\x00\x00\x00IEND\xae\x42\x60\x82"
    {
        return false;
    }
    image::image_dimensions(path).is_ok()
}

pub(crate) fn cache_cover(bytes: &[u8], covers: &Path) -> Result<PathBuf> {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hash);
    let hash = hash.finish();
    let target = covers.join(format!("{hash:016x}.png"));
    // Album tracks usually embed the same picture. While one reader prepares it, others wait for
    // the result instead of repeating the work.
    static PREPARING: [Mutex<()>; 16] = [const { Mutex::new(()) }; 16];
    let _preparing = PREPARING[(hash % 16) as usize]
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !is_valid_cached_cover(&target) {
        std::fs::create_dir_all(covers)?;
        let mut reader =
            image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16384);
        limits.max_image_height = Some(16384);
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode()?;
        let mut temporary = tempfile::NamedTempFile::new_in(covers)?;
        image
            .thumbnail(512, 512)
            .write_to(&mut temporary, image::ImageFormat::Png)?;
        temporary.as_file().sync_all()?;
        temporary.persist(&target).map_err(|e| e.error)?;
    }
    Ok(target)
}

fn file_modified_ns(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos().min(u64::MAX as u128) as u64)
}

pub fn fingerprint(path: &Path) -> (u64, u64, u64) {
    let meta = std::fs::metadata(path).ok();
    let size = meta.as_ref().map_or(0, |m| m.len());
    let modified = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos().min(u64::MAX as u128) as u64);
    let sidecar = {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        for extension in ["lrc", "LRC", "ttml", "TTML", "txt", "TXT"] {
            file_modified_ns(&path.with_extension(extension)).hash(&mut hash);
        }
        hash.finish()
    };
    (size, modified, sidecar)
}

pub fn cleanup_covers<S: Borrow<Song>>(covers: &Path, songs: &[S]) -> Result<usize> {
    // Match by filename inside the covers directory so relative/symlinked MIXDIO_DATA_DIR
    // path form changes never purge referenced cache files.
    let used_names: HashSet<_> = songs
        .iter()
        .filter_map(|s| s.borrow().cover.as_ref())
        .filter_map(|p| p.file_name())
        .map(|n| n.to_os_string())
        .collect();
    let mut removed = 0;
    for entry in std::fs::read_dir(covers)? {
        let entry = entry?;
        let path = entry.path();
        // Delete only cache files created by this scanner, never arbitrary user files.
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if entry.file_type()?.is_file()
            && path.extension().is_some_and(|s| s == "png")
            && stem.len() == 16
            && stem.chars().all(|c| c.is_ascii_hexdigit())
            && !path
                .file_name()
                .is_some_and(|name| used_names.contains(name))
        {
            std::fs::remove_file(path)?;
            removed += 1;
        }
    }
    Ok(removed)
}

fn embedded_synced_lyrics(tag: &lofty::tag::Tag) -> Option<String> {
    use lofty::{
        id3::v2::{Frame, FrameId, Id3v2Tag, SynchronizedTextFrame, TimestampFormat},
        tag::TagType,
    };
    if tag.tag_type() != TagType::Id3v2 {
        return None;
    }
    let original: Id3v2Tag = tag.clone().into();
    let Frame::Binary(frame) = original.get(&FrameId::Valid("SYLT".into()))? else {
        return None;
    };
    let lyrics = SynchronizedTextFrame::parse(&frame.data, frame.flags()).ok()?;
    if lyrics.timestamp_format != TimestampFormat::MS || lyrics.content.is_empty() {
        return None;
    }
    Some(
        lyrics
            .content
            .iter()
            .map(|(ms, text)| {
                format!(
                    "[{:02}:{:02}.{:03}]{}",
                    ms / 60000,
                    (ms / 1000) % 60,
                    ms % 1000,
                    text
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

fn read_bounded_art(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(20 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= 20 * 1024 * 1024).then_some(bytes)
}

/// Folder images are used when the track has no readable embedded cover.
fn folder_art_in(parent: &Path) -> Option<PathBuf> {
    [
        "cover.jpg",
        "cover.png",
        "folder.jpg",
        "folder.png",
        "cover.jpeg",
        "folder.jpeg",
        "Cover.jpg",
        "Folder.jpg",
    ]
    .iter()
    .map(|name| parent.join(name))
    .find(|p| p.is_file() && std::fs::metadata(p).is_ok_and(|m| m.len() <= 20 * 1024 * 1024))
}

fn folder_art(path: &Path) -> Option<PathBuf> {
    folder_art_in(path.parent()?)
}

fn folder_art_stamp_in(parent: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let Some(art) = folder_art_in(parent) else {
        return 0;
    };
    let meta = std::fs::metadata(&art).ok();
    let size = meta.as_ref().map_or(0, |m| m.len());
    let modified = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos().min(u64::MAX as u128) as u64);
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    art.hash(&mut hash);
    (size, modified).hash(&mut hash);
    hash.finish()
}

fn folder_art_stamp(path: &Path) -> u64 {
    path.parent().map_or(0, folder_art_stamp_in)
}

/// Decoded artwork ready for display, with pixels in BGRA order.
pub struct CoverPixels {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Decode a cached cover no larger than `edge` pixels per side.
pub fn load_cover_bgra(path: &Path, edge: u32) -> Result<CoverPixels> {
    let image = image::ImageReader::open(path)?
        .with_guessed_format()?
        .decode()
        .with_context(|| format!("Cannot decode {}", path.display()))?;
    let image = if image.width() > edge || image.height() > edge {
        image.thumbnail(edge, edge)
    } else {
        image
    };
    let image = image.into_rgba8();
    let (width, height) = image.dimensions();
    let mut pixels = image.into_raw();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(CoverPixels {
        width,
        height,
        pixels,
    })
}

/// Extract a harmonious dominant accent color `(h, s, l)` (all in `0.0..=1.0`) from album artwork.
/// Uses a fast 24×24 downsample and saturation-weighted 24-bin hue clustering.
pub fn extract_cover_hsl(path: &Path) -> Option<(f32, f32, f32)> {
    let img = image::open(path).ok()?;
    let small = img
        .resize_exact(24, 24, image::imageops::FilterType::Nearest)
        .to_rgb8();

    let mut bin_weight = [0.0f32; 24];
    let mut bin_h_sin = [0.0f32; 24];
    let mut bin_h_cos = [0.0f32; 24];
    let mut bin_s = [0.0f32; 24];
    let mut bin_l = [0.0f32; 24];

    for px in small.pixels() {
        let r = px[0] as f32 / 255.0;
        let g = px[1] as f32 / 255.0;
        let b = px[2] as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let l = (max + min) * 0.5;
        if delta < 0.06 || !(0.08..=0.92).contains(&l) {
            continue;
        }
        let s = delta / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
        if s < 0.14 {
            continue;
        }
        let h_deg = if (max - r).abs() < 1e-6 {
            60.0 * (((g - b) / delta).rem_euclid(6.0))
        } else if (max - g).abs() < 1e-6 {
            60.0 * (((b - r) / delta) + 2.0)
        } else {
            60.0 * (((r - g) / delta) + 4.0)
        };
        let bin = ((h_deg / 15.0).floor() as usize).min(23);
        let midtone = 1.0 - (l - 0.52).abs() * 1.3;
        let weight = s.powf(1.5) * midtone.max(0.15);
        let rad = h_deg.to_radians();
        bin_weight[bin] += weight;
        bin_h_sin[bin] += rad.sin() * weight;
        bin_h_cos[bin] += rad.cos() * weight;
        bin_s[bin] += s * weight;
        bin_l[bin] += l * weight;
    }

    let (best_bin, &best_w) = bin_weight
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))?;
    if best_w <= 0.05 {
        return None;
    }
    let h_rad = bin_h_sin[best_bin].atan2(bin_h_cos[best_bin]);
    let h = (h_rad.to_degrees().rem_euclid(360.0)) / 360.0;
    let s = (bin_s[best_bin] / best_w).clamp(0.32, 0.78);
    let l = (bin_l[best_bin] / best_w).clamp(0.38, 0.62);
    Some((h, s, l))
}
