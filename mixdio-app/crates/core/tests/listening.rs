// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Listening history, its reports and backups, and restoring playlists after an undo.

use mixdio_core::{
    backup::{self, Restore},
    browsing::{BrowsePage, BrowseRow, build_rows},
    checkup::Issue,
    library::Library,
    listening::{Listen, Period},
    model::{Song, now},
    queue::Queue,
    service::{self, LibraryCommand, LibraryEvent},
    settings::{AppPaths, Preferences},
};
use std::{collections::HashSet, path::Path, sync::Arc, time::Duration};

const HOUR: i64 = 60 * 60;
const DAY: i64 = 24 * HOUR;

fn add(library: &mut Library, root: &Path, tracks: &[(&str, &str, &str)]) {
    let songs: Vec<_> = tracks
        .iter()
        .map(|(title, artist, album)| Song {
            path: root.join(format!("{title}.flac")),
            title: (*title).into(),
            artist: (*artist).into(),
            album: (*album).into(),
            album_artist: (*artist).into(),
            duration: 200.,
            ..Default::default()
        })
        .collect();
    library
        .apply_scan(root, &songs, &HashSet::new(), false)
        .unwrap();
}

fn id(library: &Library, title: &str) -> i64 {
    let snapshot = library.full_snapshot().unwrap();
    snapshot
        .songs
        .iter()
        .find(|song| song.title == title)
        .unwrap()
        .id
}

fn listen(library: &mut Library, title: &str, at: i64, seconds: f64) {
    let song_id = id(library, title);
    library
        .add_listen(&Listen {
            song_id,
            started_at: at,
            seconds,
            counted: seconds >= 100.,
        })
        .unwrap();
}

/// A library with two tracks by one artist, one by another, and a week of listening.
fn library(root: &Path) -> (Library, i64) {
    let mut library = Library::open(&root.join("library.sqlite3")).unwrap();
    add(
        &mut library,
        root,
        &[
            ("One", "Ann", "First"),
            ("Two", "Ann; Bob", "First"),
            ("Three", "Cat", "Unknown Album"),
        ],
    );
    // Noon keeps every time below on its intended day in any time zone.
    let noon = now().div_euclid(DAY) * DAY + 12 * HOUR;
    listen(&mut library, "One", noon - DAY, 200.);
    listen(&mut library, "One", noon, 150.);
    listen(&mut library, "Two", noon, 200.);
    listen(&mut library, "Three", noon, 20.);
    listen(&mut library, "Three", noon - 10 * DAY, 180.);
    (library, noon + HOUR)
}

#[test]
fn a_report_covers_its_period_and_compares_it_with_the_one_before() {
    let temp = tempfile::tempdir().unwrap();
    let (library, now) = library(temp.path());
    let week = library.listening_report(Period::Week, now).unwrap();
    assert_eq!((week.plays, week.skips, week.tracks), (3, 1, 2));
    assert_eq!(week.seconds, 570.);
    assert_eq!(week.previous_seconds, Some(180.));
    assert_eq!(week.artists, 2);
    assert_eq!(week.buckets.len(), 7);
    assert_eq!(week.buckets[6].plays, 2);
    assert_eq!(week.buckets[5].seconds, 200.);
    assert_eq!((week.streak, week.longest_streak), (2, 2));
    assert_eq!(week.top_tracks[0].title, "One");
    assert_eq!(week.top_tracks[0].plays, 2);
    assert!(week.top_tracks[0].song_id.is_some());
    // Collaborators are credited separately, and the skipped track ranks nowhere.
    let artists: Vec<_> = week
        .top_artists
        .iter()
        .map(|artist| (artist.title.as_str(), artist.plays))
        .collect();
    assert_eq!(artists, [("Ann", 3), ("Bob", 1)]);
    assert!(week.favorite_hour().is_some());

    let month = library.listening_report(Period::Month, now).unwrap();
    assert_eq!((month.plays, month.buckets.len()), (4, 30));
    assert_eq!(month.previous_seconds, None);
    let year = library.listening_report(Period::Year, now).unwrap();
    assert_eq!((year.plays, year.buckets.len()), (4, 12));
    let all = library.listening_report(Period::AllTime, now).unwrap();
    assert_eq!((all.plays, all.buckets.len()), (4, 11));
    assert!(all.since.is_some());
    assert!(all.top_albums.iter().all(|a| a.title != "Unknown Album"));
}

#[test]
fn history_outlives_removed_tracks_and_can_be_cleared() {
    let temp = tempfile::tempdir().unwrap();
    let (mut library, now) = library(temp.path());
    let one = id(&library, "One");
    library.played(one).unwrap();
    let seen = HashSet::from([temp.path().join("Two.flac"), temp.path().join("Three.flac")]);
    library.apply_scan(temp.path(), &[], &seen, true).unwrap();
    let report = library.listening_report(Period::Week, now).unwrap();
    assert_eq!(report.top_tracks[0].title, "One");
    assert_eq!(report.top_tracks[0].song_id, None);
    let two = id(&library, "Two");
    library.played(two).unwrap();
    library.clear_listening().unwrap();
    let report = library.listening_report(Period::AllTime, now).unwrap();
    assert!(report.is_empty() && report.since.is_none() && report.streak == 0);
    let snapshot = library.full_snapshot().unwrap();
    assert!(
        snapshot
            .songs
            .iter()
            .all(|song| song.play_count == 0 && song.last_played.is_none())
    );
}

#[test]
fn backups_carry_history_once_and_older_archives_still_open() {
    let temp = tempfile::tempdir().unwrap();
    let (source, now) = library(temp.path());
    let file = temp.path().join("history.mixdio-backup");
    backup::write(&source, &file).unwrap();
    let paths = AppPaths::at(temp.path().join("target")).unwrap();
    let mut target = Library::open(&paths.database).unwrap();
    add(
        &mut target,
        temp.path(),
        &[("One", "Ann", "First"), ("Two", "Ann; Bob", "First")],
    );
    let request = Restore {
        backup: backup::read(&file).unwrap(),
        remap: None,
        preferences: false,
    };
    for _ in 0..2 {
        backup::restore(&mut target, &paths, &request).unwrap();
        let report = target.listening_report(Period::AllTime, now).unwrap();
        assert_eq!((report.plays, report.seconds), (3, 550.));
    }

    let mut document: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    document["listens"][0]["track"] = 99.into();
    std::fs::write(&file, serde_json::to_vec(&document).unwrap()).unwrap();
    assert!(backup::read(&file).is_err());
    document.as_object_mut().unwrap().remove("listens");
    std::fs::write(&file, serde_json::to_vec(&document).unwrap()).unwrap();
    assert!(backup::read(&file).unwrap().listens.is_empty());
}

#[test]
fn playlists_and_entries_can_be_put_back() {
    let temp = tempfile::tempdir().unwrap();
    let (mut library, _) = library(temp.path());
    let [one, two, three] = ["One", "Two", "Three"].map(|title| id(&library, title));
    let cover = temp.path().join("cover.png");
    let playlist = library
        .create_playlist_with("Mix", &[one, two, one, 9_999, three], Some(&cover))
        .unwrap();
    let songs = |library: &Library| -> Vec<i64> {
        let snapshot = library.full_snapshot().unwrap();
        let playlist = snapshot
            .playlists
            .iter()
            .find(|candidate| candidate.id == playlist)
            .unwrap();
        playlist.entries.iter().map(|entry| entry.song_id).collect()
    };
    assert_eq!(songs(&library), [one, two, one, three]);
    let snapshot = library.full_snapshot().unwrap();
    assert_eq!(
        snapshot.artwork.get(&format!("playlist:{playlist}")),
        Some(&cover)
    );
    let removed = snapshot.playlists[0].entries[1].id;
    library.remove_entry(removed).unwrap();
    assert_eq!(songs(&library), [one, one, three]);
    library.insert_entry(playlist, two, 1).unwrap();
    assert_eq!(songs(&library), [one, two, one, three]);
    library.insert_entry(playlist, two, 50).unwrap();
    assert_eq!(songs(&library), [one, two, one, three, two]);
    assert!(library.insert_entry(9_999, two, 0).is_err());
    assert!(library.create_playlist_with(" ", &[one], None).is_err());
}

fn queue_of(ids: &[i64], start: usize) -> Queue {
    let songs = ids
        .iter()
        .map(|id| {
            Arc::new(Song {
                id: *id,
                duration: 100.,
                ..Default::default()
            })
        })
        .collect();
    let mut queue = Queue::default();
    queue.replace(songs, start);
    queue
}

fn order(queue: &Queue) -> Vec<i64> {
    queue.ordered().iter().map(|song| song.id).collect()
}

#[test]
fn the_queue_can_be_trimmed_without_interrupting_the_current_track() {
    let mut queue = queue_of(&[1, 2, 1, 3, 2, 4], 2);
    assert_eq!(queue.remaining(), 300.);
    assert!(!queue.at_end());
    assert_eq!(queue.remove_duplicates(), 2);
    assert_eq!(order(&queue), [2, 1, 3, 4]);
    assert_eq!(queue.current().unwrap().id, 1);
    queue.clear_upcoming();
    assert_eq!(order(&queue), [2, 1]);
    assert!(queue.at_end() && queue.remaining() == 0.);

    let mut shuffled = queue_of(&[1, 2, 3, 4, 5, 6, 7, 8], 0);
    shuffled.set_shuffle(true);
    shuffled.next(false);
    shuffled.next(false);
    let heard = order(&shuffled)[..3].to_vec();
    let current = shuffled.current().unwrap().id;
    shuffled.clear_upcoming();
    assert_eq!(order(&shuffled), heard);
    assert_eq!(shuffled.current().unwrap().id, current);
    // Turning shuffle off returns the remaining tracks to their original order.
    shuffled.set_shuffle(false);
    let mut sorted = heard;
    sorted.sort_unstable();
    assert_eq!(order(&shuffled), sorted);
    assert_eq!(shuffled.current().unwrap().id, current);

    let mut empty = Queue::default();
    empty.clear_upcoming();
    assert!(empty.remove_duplicates() == 0 && !empty.at_end());
}

#[test]
fn check_up_pages_and_ordered_mixes_list_tracks() {
    let temp = tempfile::tempdir().unwrap();
    let (library, _) = library(temp.path());
    let snapshot = library.full_snapshot().unwrap();
    let mut preferences = Preferences::default();
    preferences
        .smart_playlists
        .push(mixdio_core::smart::SmartPlaylist {
            id: "custom:reverse".into(),
            name: "Reverse".into(),
            query: "sort:-title limit:2".into(),
            builtin: false,
        });
    let titles = |page: BrowsePage, query: &str| -> Vec<String> {
        build_rows(&snapshot, &page, query, &Queue::default(), &preferences)
            .into_iter()
            .filter_map(|row| match row {
                BrowseRow::Song { song, .. } => Some(song.title.clone()),
                BrowseRow::Group { .. } => None,
            })
            .collect()
    };
    assert_eq!(titles(BrowsePage::Issue(Issue::Untagged), ""), ["Three"]);
    assert_eq!(titles(BrowsePage::Issue(Issue::NoYear), "two"), ["Two"]);
    assert_eq!(
        titles(BrowsePage::SmartPlaylist("custom:reverse".into()), ""),
        ["Two", "Three"]
    );
    assert!(titles(BrowsePage::Listening, "").is_empty());
}

#[test]
fn the_library_worker_answers_reports_without_resending_the_library() {
    let temp = tempfile::tempdir().unwrap();
    let paths = AppPaths::at(temp.path().join("data")).unwrap();
    let mut library = Library::open(&paths.database).unwrap();
    add(&mut library, temp.path(), &[("One", "Ann", "First")]);
    let song_id = id(&library, "One");
    drop(library);
    let handle = service::spawn(paths);
    let next = || handle.events.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(matches!(next(), LibraryEvent::Snapshot(_)));
    for command in [
        LibraryCommand::Listened(Listen {
            song_id,
            started_at: now(),
            seconds: 150.,
            counted: true,
        }),
        LibraryCommand::ListeningReport(Period::Week),
        LibraryCommand::CheckUp,
        LibraryCommand::CreatePlaylistWith {
            name: "Queue".into(),
            songs: vec![song_id],
            cover: None,
        },
    ] {
        handle.commands.send(command).unwrap();
    }
    match next() {
        LibraryEvent::ListeningReport(report) => assert_eq!(report.plays, 1),
        _ => panic!("expected a listening report"),
    }
    match next() {
        LibraryEvent::CheckUp(findings) => {
            let missing = findings
                .iter()
                .find(|finding| finding.issue == Issue::NoArtwork)
                .unwrap();
            assert_eq!(missing.tracks, 1);
        }
        _ => panic!("expected a check-up"),
    }
    match next() {
        LibraryEvent::Snapshot(snapshot) => {
            assert_eq!(snapshot.playlists[0].entries.len(), 1);
        }
        _ => panic!("expected the updated library"),
    }
}
