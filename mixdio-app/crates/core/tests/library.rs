// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use mixdio_core::{
    library::Library,
    model::Song,
    scanner,
    settings::{Preferences, RepeatMode},
};
use std::{
    collections::HashSet,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

fn track(root: &Path, name: &str) -> Song {
    Song {
        path: root.join(name),
        title: name.into(),
        artist: "Artist".into(),
        album: "Album".into(),
        album_artist: "Artist".into(),
        duration: 1.,
        ..Default::default()
    }
}

fn wav(path: &Path) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    for _ in 0..8000 {
        writer.write_sample(100_i16).unwrap();
    }
    writer.finalize().unwrap();
}

#[test]
fn rescanning_preserves_identity_favorites_and_play_counts() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let db = root.join("library.sqlite");
    let mut library = Library::open(&db).unwrap();
    let mut song = track(root, "one.mp3");
    let seen = HashSet::from([song.path.clone()]);
    library
        .apply_scan(root, &[song.clone()], &seen, true)
        .unwrap();
    let original = library.snapshot().unwrap().songs.remove(0);
    library.favorite(original.id).unwrap();
    library.played(original.id).unwrap();
    song.title = "Updated tag".into();
    library.apply_scan(root, &[song], &seen, true).unwrap();
    let current = library.snapshot().unwrap().songs.remove(0);
    assert_eq!(current.id, original.id);
    assert_eq!(current.added_at, original.added_at);
    assert!(current.favorite);
    assert_eq!(current.play_count, 1);
    assert_eq!(current.title, "Updated tag");
    drop(library);
    assert_eq!(
        Library::open(&db).unwrap().snapshot().unwrap().songs[0],
        current
    );
}

#[test]
fn duplicate_playlist_entries_can_be_reordered_and_removed_individually() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut library = Library::open(&root.join("library.sqlite")).unwrap();
    let tracks = vec![track(root, "a.mp3"), track(root, "b.mp3")];
    library
        .apply_scan(
            root,
            &tracks,
            &tracks.iter().map(|s| s.path.clone()).collect(),
            true,
        )
        .unwrap();
    let songs = library.snapshot().unwrap().songs;
    let playlist = library.create_playlist("  Test  ").unwrap();
    for id in [songs[0].id, songs[1].id, songs[0].id] {
        library.add_to_playlist(playlist, id).unwrap();
    }
    let entries = library.snapshot().unwrap().playlists[0].entries.clone();
    library.move_entry(playlist, entries[2].id, -1).unwrap();
    let changed = library.snapshot().unwrap().playlists[0].entries.clone();
    assert_eq!(
        changed.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![entries[0].id, entries[2].id, entries[1].id]
    );
    library.remove_entry(entries[0].id).unwrap();
    assert_eq!(library.snapshot().unwrap().playlists[0].entries.len(), 2);
    library.rename_playlist(playlist, "Renamed").unwrap();
    assert_eq!(library.snapshot().unwrap().playlists[0].name, "Renamed");
    assert!(library.create_playlist(" ").is_err());
    assert!(library.add_to_playlist(playlist, 9999).is_err());
    library.delete_playlist(playlist).unwrap();
    assert!(library.snapshot().unwrap().playlists.is_empty());
}

#[test]
fn prune_only_removes_missing_tracks_inside_the_scanned_root() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("music");
    let other = temp.path().join("other");
    std::fs::create_dir_all(&root).unwrap();
    let mut library = Library::open(&temp.path().join("library.sqlite")).unwrap();
    let tracks = vec![
        track(&root, "a.mp3"),
        track(&root, "b.mp3"),
        track(&other, "c.mp3"),
    ];
    library
        .apply_scan(
            temp.path(),
            &tracks,
            &tracks.iter().map(|s| s.path.clone()).collect(),
            false,
        )
        .unwrap();
    let playlist = library.create_playlist("Pruning").unwrap();
    let songs = library.snapshot().unwrap().songs;
    library.add_to_playlist(playlist, songs[1].id).unwrap();
    library
        .apply_scan(&root, &[], &HashSet::from([tracks[0].path.clone()]), true)
        .unwrap();
    let snapshot = library.snapshot().unwrap();
    assert_eq!(snapshot.songs.len(), 2);
    assert!(snapshot.songs.iter().any(|s| s.path == tracks[2].path));
    assert!(snapshot.playlists[0].entries.is_empty());
}

#[test]
fn failed_or_partial_traversal_can_disable_pruning() {
    let temp = tempfile::tempdir().unwrap();
    let mut library = Library::open(&temp.path().join("library.sqlite")).unwrap();
    let song = track(temp.path(), "a.mp3");
    library
        .apply_scan(temp.path(), &[song], &HashSet::new(), false)
        .unwrap();
    library
        .apply_scan(temp.path(), &[], &HashSet::new(), false)
        .unwrap();
    assert_eq!(library.snapshot().unwrap().songs.len(), 1);
}

#[test]
fn removing_overlapping_roots_preserves_tracks_covered_by_remaining_root() {
    let temp = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(temp.path()).unwrap();
    let nested = root.join("album");
    std::fs::create_dir(&nested).unwrap();
    let mut library = Library::open(&root.join("library.sqlite")).unwrap();
    library.add_root(&root).unwrap();
    library.add_root(&nested).unwrap();
    let tracks = vec![track(&root, "a.mp3"), track(&nested, "b.mp3")];
    library
        .apply_scan(
            &root,
            &tracks,
            &tracks.iter().map(|s| s.path.clone()).collect(),
            true,
        )
        .unwrap();
    library.remove_root(&root).unwrap();
    assert_eq!(library.snapshot().unwrap().songs[0].path, tracks[1].path);
    library.remove_root(&nested).unwrap();
    assert!(library.snapshot().unwrap().songs.is_empty());
}

#[test]
fn preferences_survive_reopening() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("db.sqlite");
    let mut library = Library::open(&path).unwrap();
    library
        .save_preferences(&Preferences {
            volume: 0.25,
            shuffle: true,
            repeat: RepeatMode::One,
            ..Default::default()
        })
        .unwrap();
    drop(library);
    let prefs = Library::open(&path)
        .unwrap()
        .snapshot()
        .unwrap()
        .preferences;
    assert_eq!(prefs.volume, 0.25);
    assert!(prefs.shuffle);
    assert_eq!(prefs.repeat, RepeatMode::One);
}

#[test]
fn scanner_reads_real_audio_and_keeps_corrupt_paths_seen() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("music");
    std::fs::create_dir(&root).unwrap();
    wav(&root.join("Track.WAV"));
    std::fs::write(root.join("bad.mp3"), "not audio").unwrap();
    std::fs::write(root.join("ignored.wma"), "not supported").unwrap();
    let cancel = AtomicBool::new(false);
    let mut last = None;
    let scan = scanner::scan(&root, &temp.path().join("covers"), &cancel, |p| {
        last = Some(p)
    })
    .unwrap();
    assert_eq!(scan.songs.len(), 1);
    assert_eq!(scan.songs[0].title, "Track");
    assert!((scan.songs[0].duration - 1.).abs() < 0.01);
    assert_eq!(scan.seen.len(), 2);
    assert_eq!(scan.warnings.len(), 1);
    assert_eq!(last.unwrap().skipped, 1);
    assert!(scan.can_prune);
    assert!(!scan.cancelled);
}

#[test]
fn cancellation_does_not_return_a_completed_scan() {
    let temp = tempfile::tempdir().unwrap();
    let cancel = AtomicBool::new(true);
    wav(&temp.path().join("track.wav"));
    let scan = scanner::scan(temp.path(), &temp.path().join("covers"), &cancel, |_| {}).unwrap();
    assert!(scan.cancelled);
    assert!(scan.songs.is_empty());
    cancel.store(false, Ordering::Relaxed);
    assert!(scanner::scan(&temp.path().join("missing"), temp.path(), &cancel, |_| {}).is_err());
}

#[test]
fn wav_decoding_and_seeking_use_the_actual_playback_decoder() {
    use mixdio_core::playback::decoder::UniversalDecoder;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("audio.wav");
    wav(&path);
    let mut source = UniversalDecoder::open(&path).unwrap();
    assert_eq!(source.total_duration().unwrap().as_secs(), 1);
    assert!(source.next().unwrap() > 0.);
    source.seek(std::time::Duration::from_millis(500)).unwrap();
    assert!(source.count() > 0);
}

#[test]
fn unreadable_tracks_seen_during_rescan_keep_existing_user_data() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("music");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("track.wav");
    wav(&path);
    let mut library = Library::open(&temp.path().join("library.sqlite")).unwrap();
    let cancel = AtomicBool::new(false);
    let first = scanner::scan(&root, &temp.path().join("covers"), &cancel, |_| {}).unwrap();
    library
        .apply_scan(&root, &first.songs, &first.seen, first.can_prune)
        .unwrap();
    let id = library.snapshot().unwrap().songs[0].id;
    library.favorite(id).unwrap();
    library.played(id).unwrap();
    std::fs::write(path, "temporarily unreadable audio").unwrap();
    let second = scanner::scan(&root, &temp.path().join("covers"), &cancel, |_| {}).unwrap();
    assert_eq!(second.warnings.len(), 1);
    assert!(second.songs.is_empty());
    library
        .apply_scan(&root, &second.songs, &second.seen, second.can_prune)
        .unwrap();
    let song = library.snapshot().unwrap().songs.remove(0);
    assert_eq!(song.id, id);
    assert!(song.favorite);
    assert_eq!(song.play_count, 1);
}

#[test]
fn song_and_playlist_ids_are_never_reused_after_deletion() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("music");
    std::fs::create_dir(&root).unwrap();
    let mut library = Library::open(&temp.path().join("library.sqlite")).unwrap();
    let a = track(&root, "a.mp3");
    library
        .apply_scan(
            &root,
            std::slice::from_ref(&a),
            &HashSet::from([a.path.clone()]),
            true,
        )
        .unwrap();
    let first_id = library.full_snapshot().unwrap().songs[0].id;
    // Delete the highest-ID song by pruning it.
    library
        .apply_scan(&root, &[], &HashSet::new(), true)
        .unwrap();
    assert!(library.full_snapshot().unwrap().songs.is_empty());
    // Import a brand-new track; it must not recycle first_id.
    let b = track(&root, "b.mp3");
    library
        .apply_scan(
            &root,
            std::slice::from_ref(&b),
            &HashSet::from([b.path.clone()]),
            true,
        )
        .unwrap();
    let second_id = library.full_snapshot().unwrap().songs[0].id;
    assert!(second_id > first_id, "song ID {first_id} was reused");

    let p1 = library.create_playlist("First").unwrap();
    library.delete_playlist(p1).unwrap();
    let p2 = library.create_playlist("Second").unwrap();
    assert!(p2 > p1, "playlist ID {p1} was reused");
}

#[test]
fn truncated_cached_cover_is_regenerated_on_rescan() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("music");
    let covers = temp.path().join("covers");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("track.mp3");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3"),
        &path,
    )
    .unwrap();
    image::RgbImage::from_pixel(16, 16, image::Rgb([100, 120, 140]))
        .save(root.join("cover.png"))
        .unwrap();
    let cancel = AtomicBool::new(false);
    let first = scanner::scan(&root, &covers, &cancel, |_| {}).unwrap();
    let cover_path = first.songs[0].cover.clone().expect("cover cached");
    let valid_len = std::fs::metadata(&cover_path).unwrap().len();
    assert!(valid_len > 33);
    // Truncate the cached PNG to simulate an interrupted write.
    std::fs::write(&cover_path, b"\x89PNG\r\n\x1a\ntruncated").unwrap();
    let second = scanner::scan_cached(&root, &covers, &cancel, &first.songs, |_| {}).unwrap();
    assert_eq!(
        second.songs.len(),
        1,
        "rescan must regenerate truncated cover instead of skipping"
    );
    assert!(image::open(&cover_path).is_ok());
}

#[cfg(unix)]
#[test]
fn non_utf8_unix_paths_round_trip_without_colliding() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("music");
    std::fs::create_dir(&root).unwrap();
    let mut library = Library::open(&temp.path().join("library.sqlite")).unwrap();
    let p1 = root.join(OsString::from_vec(b"track_\xff.mp3".to_vec()));
    let p2 = root.join(OsString::from_vec(b"track_\xfe.mp3".to_vec()));
    let s1 = Song {
        path: p1.clone(),
        title: "One".into(),
        ..Default::default()
    };
    let s2 = Song {
        path: p2.clone(),
        title: "Two".into(),
        ..Default::default()
    };
    library
        .apply_scan(
            &root,
            &[s1, s2],
            &HashSet::from([p1.clone(), p2.clone()]),
            false,
        )
        .unwrap();
    let songs = library.full_snapshot().unwrap().songs;
    assert_eq!(songs.len(), 2);
    let paths: HashSet<_> = songs.iter().map(|s| s.path.clone()).collect();
    assert!(paths.contains(&p1));
    assert!(paths.contains(&p2));
}

#[test]
fn replace_root_preserves_metadata_and_remaps_exclusions_and_offsets() {
    let temp = tempfile::tempdir().unwrap();
    let old = dunce::canonicalize(temp.path()).unwrap().join("old");
    let new = dunce::canonicalize(temp.path()).unwrap().join("new");
    std::fs::create_dir_all(old.join("Hidden")).unwrap();
    std::fs::create_dir_all(new.join("Hidden")).unwrap();
    wav(&old.join("song.wav"));
    wav(&new.join("song.wav"));
    let mut library = Library::open(&temp.path().join("library.sqlite")).unwrap();
    library.add_root(&old).unwrap();
    let mut song = track(&old, "song.wav");
    song.details.lyrics = "[00:01.00]Kept lyrics".into();
    library
        .apply_scan(&old, &[song.clone()], &HashSet::from([song.path]), false)
        .unwrap();
    let mut prefs = library.full_snapshot().unwrap().preferences;
    prefs.excluded_folders.push(old.join("Hidden"));
    prefs.lyric_offsets.insert(old.join("song.wav"), 250);
    library.save_preferences(&prefs).unwrap();
    library.replace_root(&old, &new).unwrap();
    let after = library.full_snapshot().unwrap();
    assert_eq!(after.songs.len(), 1);
    assert_eq!(after.songs[0].path, new.join("song.wav"));
    assert_eq!(after.songs[0].details.lyrics, "[00:01.00]Kept lyrics");
    assert_eq!(after.preferences.excluded_folders, vec![new.join("Hidden")]);
    assert_eq!(after.preferences.lyric_offsets[&new.join("song.wav")], 250);
}

#[test]
fn scans_hand_over_tracks_in_batches_and_keep_them_when_cancelled() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("music");
    std::fs::create_dir(&root).unwrap();
    wav(&root.join("000.wav"));
    for index in 1..450 {
        std::fs::copy(root.join("000.wav"), root.join(format!("{index:03}.wav"))).unwrap();
    }
    std::fs::write(root.join("broken.flac"), b"not audio").unwrap();
    let scan = |cancel_after: usize| {
        let cancel = AtomicBool::new(false);
        let mut batches = Vec::new();
        let mut last = scanner::ScanProgress::default();
        let result = scanner::scan_batched::<Song>(
            &root,
            &temp.path().join("covers"),
            &cancel,
            &[],
            &Preferences::default(),
            |p| last = p,
            |batch| {
                batches.push(batch);
                cancel.store(batches.len() >= cancel_after, Ordering::Relaxed);
                Ok(())
            },
        )
        .unwrap();
        (result, batches, last)
    };

    let (result, batches, last) = scan(usize::MAX);
    assert!(!result.cancelled && result.can_prune);
    assert_eq!(result.warnings.len(), 1);
    assert_eq!(result.seen.len(), 451);
    assert!(batches.len() > 1);
    let paths: HashSet<_> = batches.iter().flatten().map(|s| &s.path).collect();
    assert_eq!(paths.len(), 450);
    assert_eq!(
        (last.total, last.discovered, last.imported),
        (451, 451, 450)
    );

    let (result, batches, _) = scan(1);
    assert!(result.cancelled);
    let read = batches.iter().flatten().count();
    assert!((200..450).contains(&read), "{read}");
}

#[test]
fn a_failed_save_stops_the_scan() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("music");
    std::fs::create_dir(&root).unwrap();
    wav(&root.join("000.wav"));
    for index in 1..300 {
        std::fs::copy(root.join("000.wav"), root.join(format!("{index:03}.wav"))).unwrap();
    }
    let mut saves = 0;
    let result = scanner::scan_batched::<Song>(
        &root,
        &temp.path().join("covers"),
        &AtomicBool::new(false),
        &[],
        &Preferences::default(),
        |_| {},
        |_| {
            saves += 1;
            anyhow::bail!("disk full")
        },
    );
    assert!(result.is_err());
    assert_eq!(saves, 1);
}

#[test]
fn saved_preferences_are_read_without_touching_the_library() {
    let temp = tempfile::tempdir().unwrap();
    let database = temp.path().join("library.sqlite3");
    let read = mixdio_core::library::saved_preferences;
    assert!(!read(&database).light_theme);
    assert!(!database.exists(), "looking must not create a library");

    let mut library = Library::open(&database).unwrap();
    let preferences = Preferences {
        light_theme: true,
        ..Default::default()
    };
    library.save_preferences(&preferences).unwrap();
    assert!(read(&database).light_theme, "also while it is open");
    drop(library);
    assert!(read(&database).light_theme);

    std::fs::write(&database, "not a database").unwrap();
    assert!(!read(&database).light_theme);
}
