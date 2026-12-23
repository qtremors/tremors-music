// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use mixdio_core::{
    browsing::{BrowsePage, BrowseRow, build_rows, song_index, visible_songs},
    model::{Playlist, PlaylistEntry, Snapshot, Song},
    queue::Queue,
    settings::Preferences,
    views::{PageView, SortKey, ViewKind},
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
    let view = ViewKind::ArtistAlbums.default_view();
    let albums = artist_albums(&snapshot, "Guest", view);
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
    assert!(artist_albums(&snapshot, "Missing", view).is_empty());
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
    let titles = |sort, descending| {
        group_titles(&rows_sorted(
            &snapshot,
            &BrowsePage::Albums,
            sort,
            descending,
        ))
    };
    assert_eq!(titles(SortKey::Title, true), ["C", "B", "A"]);
    assert_eq!(titles(SortKey::Year, false), ["C", "B", "A"]);
    assert_eq!(titles(SortKey::Artist, false), ["C", "B", "A"]);
    assert_eq!(titles(SortKey::Added, true), ["B", "A", "C"]);
}

fn rows_sorted(
    snapshot: &Snapshot,
    page: &BrowsePage,
    sort: SortKey,
    descending: bool,
) -> Vec<BrowseRow> {
    let kind = ViewKind::of(page).unwrap();
    let mut preferences = Preferences::default();
    let view = PageView {
        sort,
        descending,
        ..kind.default_view()
    };
    preferences.views.set(kind, view);
    assert_eq!(preferences.view(kind), view, "{kind:?} offers {sort:?}");
    build_rows(snapshot, page, "", &Queue::default(), &preferences)
}

#[test]
fn every_page_keeps_all_of_its_entries_in_every_order() {
    use mixdio_core::model::{Playlist, PlaylistEntry};
    let mut songs = Vec::new();
    for id in 1..=12 {
        let mut entry = song(id, &format!("Track {id}"), &format!("Artist {}", id % 3));
        entry.album = format!("Album {}", id % 4);
        entry.genre = format!("Genre {}", id % 2);
        entry.path = format!("/music/{}/{id}.flac", id % 5).into();
        entry.play_count = id as u32 % 3 + 1;
        entry.last_played = Some(id * 10);
        entry.favorite = true;
        songs.push(entry);
    }
    let snapshot = Snapshot {
        roots: vec!["/music".into()],
        playlists: vec![Playlist {
            id: 1,
            name: "Mix".into(),
            // The same track twice.
            entries: [3, 1, 3, 2]
                .into_iter()
                .enumerate()
                .map(|(index, song_id)| PlaylistEntry {
                    id: index as i64 + 1,
                    song_id,
                })
                .collect(),
        }],
        songs: shared(songs),
        ..Default::default()
    };
    let pages = [
        (BrowsePage::Library, 12),
        (BrowsePage::Favorites, 12),
        (BrowsePage::Recent, 12),
        (BrowsePage::MostPlayed, 12),
        (BrowsePage::RecentlyPlayed, 12),
        (BrowsePage::Albums, 12),
        (BrowsePage::Artists, 3),
        (BrowsePage::Artist("Artist 1".into()), 4),
        (BrowsePage::Genres, 2),
        (BrowsePage::Genre("Genre 1".into()), 6),
        (BrowsePage::Playlists, 1),
        (BrowsePage::Playlist(1), 4),
        (BrowsePage::SmartPlaylist("builtin:hires".into()), 0),
        (BrowsePage::FolderBrowser, 1),
        (BrowsePage::Folder("/music".into()), 5),
        (BrowsePage::Folder("/music/2".into()), 3),
    ];
    for (page, count) in pages {
        for sort in ViewKind::of(&page).unwrap().sorts() {
            for descending in [false, true] {
                let rows = rows_sorted(&snapshot, &page, *sort, descending);
                assert_eq!(rows.len(), count, "{page:?} by {sort:?}");
            }
        }
    }
    let entries = |sort, descending| -> Vec<i64> {
        rows_sorted(&snapshot, &BrowsePage::Playlist(1), sort, descending)
            .iter()
            .filter_map(|row| match row {
                BrowseRow::Song { entry, .. } => *entry,
                BrowseRow::Group { .. } => None,
            })
            .collect()
    };
    assert_eq!(entries(SortKey::Default, false), [1, 2, 3, 4]);
    assert_eq!(entries(SortKey::Default, true), [4, 3, 2, 1]);
    assert_eq!(entries(SortKey::Title, false), [2, 4, 1, 3]);
}

#[test]
fn collections_sort_by_their_totals() {
    let track = |id: i64, artist: &str, album: &str, plays, last_played| Song {
        album: album.into(),
        play_count: plays,
        last_played,
        duration: 100.,
        ..song(id, &format!("Track {id}"), artist)
    };
    let snapshot = Snapshot {
        songs: shared([
            track(1, "Amy", "One", 1, Some(5)),
            track(2, "Amy", "Two", 1, None),
            track(3, "Bob", "Three", 9, Some(3)),
            track(4, "Cat", "Four", 0, None),
            track(5, "Cat", "Four", 0, None),
            track(6, "Cat", "Four", 0, None),
        ]),
        ..Default::default()
    };
    let artists = |sort, descending| {
        group_titles(&rows_sorted(
            &snapshot,
            &BrowsePage::Artists,
            sort,
            descending,
        ))
    };
    assert_eq!(artists(SortKey::Albums, true), ["Amy", "Bob", "Cat"]);
    assert_eq!(artists(SortKey::Tracks, true), ["Cat", "Amy", "Bob"]);
    assert_eq!(artists(SortKey::Duration, false), ["Bob", "Amy", "Cat"]);
    assert_eq!(artists(SortKey::Plays, true), ["Bob", "Amy", "Cat"]);
    // Artists never played stay at the end.
    assert_eq!(artists(SortKey::LastPlayed, true), ["Amy", "Bob", "Cat"]);
    assert_eq!(artists(SortKey::LastPlayed, false), ["Bob", "Amy", "Cat"]);
}

#[test]
fn orders_saved_by_older_versions_carry_over() {
    let old = r#"{"volume":0.4,"sort":"Artist","descending":true,
        "album_sort":"Year","albums_descending":true}"#;
    let preferences = serde_json::from_str::<Preferences>(old)
        .unwrap()
        .sanitized();
    assert_eq!(preferences.volume, 0.4);
    let songs = preferences.view(ViewKind::Songs);
    assert!(songs.sort == SortKey::Artist && songs.descending);
    let albums = preferences.view(ViewKind::Albums);
    assert!(albums.sort == SortKey::Year && albums.descending);
    assert_eq!(
        preferences.view(ViewKind::Playlist).sort,
        SortKey::Default,
        "playlists keep their own order"
    );
    // Once saved in the new form, the old values no longer apply.
    let saved = serde_json::to_string(&preferences).unwrap();
    assert!(!saved.contains("album_sort"));
}
