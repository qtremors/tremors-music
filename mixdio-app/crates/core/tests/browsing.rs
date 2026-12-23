// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use mixdio_core::{
    browsing::{BrowsePage, BrowseRow, build_rows, song_index, visible_songs},
    model::{Playlist, PlaylistEntry, Snapshot, Song},
    queue::Queue,
    settings::Preferences,
};

fn song(id: i64, title: &str, artist: &str) -> Song {
    Song {
        id,
        title: title.into(),
        artist: artist.into(),
        album: "Shared album".into(),
        album_artist: artist.into(),
        ..Default::default()
    }
}

/// Snapshots and queues share songs.
fn shared(songs: impl IntoIterator<Item = Song>) -> Vec<std::sync::Arc<Song>> {
    songs.into_iter().map(Into::into).collect()
}

fn rows(snapshot: &Snapshot, page: &BrowsePage, query: &str, queue: &Queue) -> Vec<BrowseRow> {
    build_rows(snapshot, page, query, queue, &Preferences::default())
}

#[test]
fn search_groups_do_not_shift_playable_song_selection() {
    let snapshot = Snapshot {
        songs: shared([song(1, "Blue sky", "Blue"), song(2, "Blue", "Other")]),
        ..Default::default()
    };
    let results = rows(&snapshot, &BrowsePage::Search, "Blue", &Queue::default());
    assert!(matches!(results.first(), Some(BrowseRow::Group { .. })));
    assert_eq!(song_index(&results, 0), None);
    assert_eq!(song_index(&results, 1), None);
    assert_eq!(song_index(&results, 2), Some(0));
    assert_eq!(song_index(&results, 3), Some(1));
    assert_eq!(song_index(&results, usize::MAX), None);
    assert_eq!(
        visible_songs(&results)
            .iter()
            .map(|s| s.id)
            .collect::<Vec<_>>(),
        vec![2, 1]
    );
}

#[test]
fn filtered_queue_rows_keep_their_original_duplicate_positions() {
    let mut queue = Queue::default();
    queue.replace(
        vec![
            song(1, "Keep", "A"),
            song(2, "Other", "B"),
            song(1, "Keep", "A"),
        ],
        2,
    );
    let results = rows(&Snapshot::default(), &BrowsePage::Queue, "Keep", &queue);
    let positions: Vec<_> = results
        .iter()
        .map(|row| match row {
            BrowseRow::Song { queue_index, .. } => *queue_index,
            _ => panic!("queue results must be songs"),
        })
        .collect();
    assert_eq!(positions, vec![Some(0), Some(2)]);
    assert_eq!(visible_songs(&results).len(), 2);
    assert_eq!(queue.current_index(), Some(2));
}

#[test]
fn playlist_filtering_preserves_entry_identity_and_order() {
    let snapshot = Snapshot {
        songs: shared([song(1, "Keep", "A"), song(2, "Other", "B")]),
        playlists: vec![Playlist {
            id: 10,
            name: "Duplicates".into(),
            entries: vec![
                PlaylistEntry { id: 21, song_id: 1 },
                PlaylistEntry { id: 22, song_id: 2 },
                PlaylistEntry { id: 23, song_id: 1 },
            ],
        }],
        ..Default::default()
    };
    let results = rows(
        &snapshot,
        &BrowsePage::Playlist(10),
        "Keep",
        &Queue::default(),
    );
    let entries: Vec<_> = results
        .iter()
        .map(|row| match row {
            BrowseRow::Song { entry, .. } => *entry,
            _ => panic!("playlist results must be songs"),
        })
        .collect();
    assert_eq!(entries, vec![Some(21), Some(23)]);
    assert_eq!(
        visible_songs(&results)
            .iter()
            .map(|s| s.id)
            .collect::<Vec<_>>(),
        vec![1, 1]
    );
}

#[test]
fn albums_with_the_same_title_keep_distinct_album_artists() {
    let snapshot = Snapshot {
        songs: shared([song(1, "A", "First"), song(2, "B", "Second")]),
        ..Default::default()
    };
    let groups = rows(&snapshot, &BrowsePage::Albums, "", &Queue::default());
    assert_eq!(groups.len(), 2);
    let tracks = rows(
        &snapshot,
        &BrowsePage::Album("Shared album".into(), "Second".into()),
        "",
        &Queue::default(),
    );
    assert_eq!(visible_songs(&tracks)[0].id, 2);
}

#[test]
fn empty_search_and_missing_playlists_have_no_playable_results() {
    let snapshot = Snapshot {
        songs: shared([song(1, "One", "A")]),
        ..Default::default()
    };
    for (page, query) in [(BrowsePage::Search, "  "), (BrowsePage::Playlist(99), "")] {
        let results = rows(&snapshot, &page, query, &Queue::default());
        assert!(results.is_empty());
        assert!(visible_songs(&results).is_empty());
    }
}

#[test]
fn home_shelves_rank_whole_albums_and_keep_album_artists_distinct() {
    use mixdio_core::browsing::home_sections;
    let snapshot = Snapshot {
        songs: shared([
            Song {
                added_at: 10,
                play_count: 3,
                ..song(1, "One", "First")
            },
            Song {
                added_at: 30,
                play_count: 4,
                ..song(2, "Two", "First")
            },
            Song {
                added_at: 20,
                play_count: 6,
                ..song(3, "Three", "Second")
            },
            Song {
                album: "Unplayed".into(),
                added_at: 40,
                ..song(4, "Four", "Third")
            },
        ]),
        ..Default::default()
    };
    let sections = home_sections(&snapshot);
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[0].rows.len(), 3);
    let pages = |section: usize| {
        sections[section]
            .rows
            .iter()
            .map(|row| match row {
                BrowseRow::Group { page, .. } => page.clone(),
                _ => panic!("home shelves must contain collections"),
            })
            .collect::<Vec<_>>()
    };
    assert!(
        pages(0)
            == vec![
                BrowsePage::Album("Unplayed".into(), "Third".into()),
                BrowsePage::Album("Shared album".into(), "First".into()),
                BrowsePage::Album("Shared album".into(), "Second".into()),
            ]
    );
    assert!(
        pages(1)
            == vec![
                BrowsePage::Album("Shared album".into(), "First".into()),
                BrowsePage::Album("Shared album".into(), "Second".into()),
            ]
    );
}

#[test]
fn home_shelves_are_bounded_and_do_not_fabricate_content() {
    use mixdio_core::browsing::home_sections;
    assert!(home_sections(&Snapshot::default()).is_empty());
    let snapshot = Snapshot {
        songs: shared((0..50).map(|id| Song {
            album: format!("Album {id}"),
            added_at: id,
            play_count: 1,
            ..song(id, "Track", "Artist")
        })),
        playlists: vec![Playlist {
            id: 9,
            name: "Empty mix".into(),
            entries: vec![],
        }],
        ..Default::default()
    };
    let sections = home_sections(&snapshot);
    assert_eq!(sections.len(), 3);
    assert_eq!(sections[0].rows.len(), 8);
    assert_eq!(sections[1].rows.len(), 8);
    assert_eq!(sections[2].rows.len(), 1);
    assert!(matches!(
        &sections[2].rows[0],
        BrowseRow::Group {
            page: BrowsePage::Playlist(9),
            cover: None,
            ..
        }
    ));
    assert!(
        build_rows(
            &snapshot,
            &BrowsePage::Home,
            "",
            &Queue::default(),
            &Preferences::default()
        )
        .is_empty()
    );
}

#[test]
fn artist_album_navigation_includes_compilations_and_excludes_other_performers() {
    use mixdio_core::browsing::artist_albums;
    let snapshot = Snapshot {
        songs: shared([
            Song {
                album_artist: "Various artists".into(),
                ..song(1, "Feature", "Guest")
            },
            Song {
                album_artist: "Various artists".into(),
                ..song(4, "Another performer", "Someone else")
            },
            Song {
                album: "Solo record".into(),
                ..song(2, "Solo", "Guest")
            },
            Song {
                album: "Different record".into(),
                ..song(3, "Other", "Someone else")
            },
        ]),
        ..Default::default()
    };
    let albums = artist_albums(&snapshot, "Guest");
    assert_eq!(albums.len(), 2);
    for album in albums {
        let BrowseRow::Group { page, subtitle, .. } = album else {
            panic!("expected an album");
        };
        if matches!(&page, BrowsePage::Album(_, artist) if artist == "Various artists") {
            assert!(subtitle.ends_with("2 tracks"));
        }
        let tracks = visible_songs(&rows(&snapshot, &page, "", &Queue::default()));
        assert!(tracks.iter().any(|s| s.artist == "Guest"));
    }
    assert!(artist_albums(&snapshot, "Missing").is_empty());
}

fn group_titles(rows: &[BrowseRow]) -> Vec<String> {
    rows.iter()
        .filter_map(|row| match row {
            BrowseRow::Group { title, .. } => Some(title.clone()),
            BrowseRow::Song { .. } => None,
        })
        .collect()
}

#[test]
fn collections_ignore_case_and_order_numbers_by_value() {
    let album = |id: i64, title: &str| Song {
        album: title.into(),
        ..song(id, &format!("Track {id}"), "Artist")
    };
    let snapshot = Snapshot {
        songs: shared([
            album(10, "Volume 10"),
            album(2, "volume 2"),
            album(3, "Zebra"),
            album(4, "abba"),
        ]),
        ..Default::default()
    };
    let albums = rows(&snapshot, &BrowsePage::Albums, "", &Queue::default());
    assert_eq!(
        group_titles(&albums),
        ["abba", "volume 2", "Volume 10", "Zebra"]
    );
    let songs = rows(&snapshot, &BrowsePage::Library, "", &Queue::default());
    assert_eq!(
        visible_songs(&songs)
            .iter()
            .map(|s| s.id)
            .collect::<Vec<_>>(),
        [2, 3, 4, 10]
    );
}

#[test]
fn albums_sort_by_year_artist_and_date_added() {
    use mixdio_core::settings::AlbumSort;
    let album = |id: i64, title: &str, artist: &str, year: u32, added_at: i64| Song {
        album: title.into(),
        year: Some(year),
        added_at,
        ..song(id, title, artist)
    };
    let snapshot = Snapshot {
        songs: shared([
            album(1, "A", "Zed", 2001, 5),
            album(2, "B", "Amy", 1999, 9),
            album(3, "C", "Amy", 1990, 1),
        ]),
        ..Default::default()
    };
    let titles = |album_sort, albums_descending| {
        group_titles(&build_rows(
            &snapshot,
            &BrowsePage::Albums,
            "",
            &Queue::default(),
            &Preferences {
                album_sort,
                albums_descending,
                ..Default::default()
            },
        ))
    };
    assert_eq!(titles(AlbumSort::Title, true), ["C", "B", "A"]);
    assert_eq!(titles(AlbumSort::Year, false), ["C", "B", "A"]);
    assert_eq!(titles(AlbumSort::Artist, false), ["C", "B", "A"]);
    assert_eq!(titles(AlbumSort::Added, true), ["B", "A", "C"]);
}
