// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use mixdio_core::{
    library::Library,
    model::{Snapshot, Song},
    queue::QueueState,
    settings::Preferences,
    snapshot::{Change, load, refresh},
};
use std::{collections::HashSet, path::Path, sync::Arc};

fn library(root: &Path) -> Library {
    let mut library = Library::open(&root.join("library.sqlite3")).unwrap();
    let songs: Vec<_> = ["a", "b", "c"]
        .map(|name| Song {
            path: root.join(name),
            title: name.into(),
            duration: 30.,
            ..Default::default()
        })
        .into();
    library
        .apply_scan(root, &songs, &HashSet::new(), false)
        .unwrap();
    library
}

fn shared(a: &Snapshot, b: &Snapshot) -> Vec<bool> {
    a.songs
        .iter()
        .zip(&b.songs)
        .map(|(a, b)| Arc::ptr_eq(a, b))
        .collect()
}

#[test]
fn track_changes_replace_only_the_affected_track() {
    let temp = tempfile::tempdir().unwrap();
    let mut library = library(temp.path());
    let before = load(&library).unwrap();
    let id = before.songs[1].id;
    library.favorite(id).unwrap();
    library.played(id).unwrap();
    let after = refresh(&library, &before, &Change::Songs(vec![id])).unwrap();
    assert_eq!(shared(&before, &after), [true, false, true]);
    assert!(after.songs[1].favorite);
    assert_eq!(after.songs[1].play_count, 1);
    assert_eq!(after.overview.favorites, 1);
    assert!(!after.same_library(&before));
}

#[test]
fn a_full_refresh_shares_unchanged_tracks_and_sees_removed_ones() {
    let temp = tempfile::tempdir().unwrap();
    let mut library = library(temp.path());
    let before = load(&library).unwrap();
    let same = refresh(&library, &before, &Change::Everything).unwrap();
    assert!(same.same_library(&before));
    let seen = HashSet::from([temp.path().join("a"), temp.path().join("c")]);
    library.apply_scan(temp.path(), &[], &seen, true).unwrap();
    // A targeted change to a track that is gone falls back to reading everything.
    let removed = before.songs[1].id;
    let after = refresh(&library, &before, &Change::Songs(vec![removed])).unwrap();
    assert_eq!(after.songs.len(), 2);
}

#[test]
fn playlists_and_preferences_reuse_tracks_unless_the_filter_changes() {
    let temp = tempfile::tempdir().unwrap();
    let mut library = library(temp.path());
    let before = load(&library).unwrap();
    let playlist = library.create_playlist("Mix").unwrap();
    library
        .add_to_playlist(playlist, before.songs[0].id)
        .unwrap();
    let after = refresh(&library, &before, &Change::Curation).unwrap();
    assert_eq!(shared(&before, &after), [true; 3]);
    assert_eq!(after.playlists[0].entries.len(), 1);

    let mut preferences = Preferences {
        volume: 0.2,
        ..Default::default()
    };
    library.save_preferences(&preferences).unwrap();
    let quieter = refresh(&library, &after, &Change::Preferences).unwrap();
    assert!(quieter.same_library(&after));
    assert_eq!(quieter.preferences.volume, 0.2);

    preferences.minimum_duration = 60;
    library.save_preferences(&preferences).unwrap();
    let filtered = refresh(&library, &quieter, &Change::Preferences).unwrap();
    assert!(filtered.songs.is_empty());
}

#[test]
fn a_saved_position_overrides_the_session_until_the_queue_is_saved_again() {
    let temp = tempfile::tempdir().unwrap();
    let mut library = library(temp.path());
    let mut session = QueueState {
        song_ids: vec![1],
        order: vec![0],
        cursor: Some(0),
        position: 3.,
    };
    library.save_session(&session).unwrap();
    library.save_position(12.5).unwrap();
    assert_eq!(library.snapshot().unwrap().session.position, 12.5);
    library.save_position(f64::NAN).unwrap();
    assert_eq!(library.snapshot().unwrap().session.position, 0.);
    session.position = 1.;
    library.save_session(&session).unwrap();
    assert_eq!(library.snapshot().unwrap().session.position, 1.);
    library.save_position(9.).unwrap();
    library
        .save_shutdown_state(&session, &Preferences::default())
        .unwrap();
    assert_eq!(library.snapshot().unwrap().session.position, 1.);
}

#[test]
fn a_playlist_gets_a_collage_once_it_has_four_different_covers() {
    let temp = tempfile::tempdir().unwrap();
    let mut library = library(temp.path());
    let songs: Vec<_> = (0..5)
        .map(|index| Song {
            path: temp.path().join(format!("covered-{index}")),
            // The first two tracks come from the same album.
            cover: Some(temp.path().join(format!("cover-{}", index.max(1)))),
            ..Default::default()
        })
        .collect();
    library
        .apply_scan(temp.path(), &songs, &HashSet::new(), false)
        .unwrap();
    let playlist = library.create_playlist("Mix").unwrap();
    let mut current = load(&library).unwrap();
    let mut covered: Vec<_> = current
        .songs
        .iter()
        .filter(|song| song.cover.is_some())
        .cloned()
        .collect();
    covered.sort_by_key(|song| song.path.clone());
    assert_eq!(covered.len(), 5);
    for (added, song) in covered.iter().enumerate() {
        library.add_to_playlist(playlist, song.id).unwrap();
        current = refresh(&library, &current, &Change::Curation).unwrap();
        let covers = current.overview.playlist_covers.get(&playlist);
        assert_eq!(covers.is_some(), added == 4);
    }
    let expected = [1, 2, 3, 4].map(|index| temp.path().join(format!("cover-{index}")));
    assert_eq!(current.overview.playlist_covers[&playlist], expected);
}
