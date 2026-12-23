// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use crate::{
    model::{Snapshot, Song, count_label},
    queue::Queue,
    settings::{AlbumSort, Preferences, SongSort},
    text::{Words, contains_lowercase, natural_key},
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

/// Sort shared songs in place. Text sorts ignore case and order embedded numbers by value.
pub fn sort_songs(songs: &mut [Arc<Song>], sort: SongSort, descending: bool) {
    let mut keyed: Vec<(String, String, Arc<Song>)> = songs
        .iter()
        .map(|song| {
            let primary = match sort {
                SongSort::Artist => natural_key(&song.artist),
                SongSort::Album => natural_key(&song.album),
                _ => String::new(),
            };
            (primary, natural_key(&song.title), Arc::clone(song))
        })
        .collect();
    keyed.sort_unstable_by(|(primary_a, title_a, a), (primary_b, title_b, b)| {
        let order = match sort {
            SongSort::Title => std::cmp::Ordering::Equal,
            SongSort::Artist => primary_a.cmp(primary_b),
            SongSort::Album => primary_a
                .cmp(primary_b)
                .then(a.disc.cmp(&b.disc))
                .then(a.track.cmp(&b.track)),
            SongSort::Duration => a.duration.total_cmp(&b.duration),
            SongSort::Year => a.year.cmp(&b.year),
            SongSort::Added => a.added_at.cmp(&b.added_at),
            SongSort::Size => a.details.file_size.cmp(&b.details.file_size),
        }
        .then_with(|| title_a.cmp(title_b))
        .then(a.id.cmp(&b.id));
        if descending { order.reverse() } else { order }
    });
    for (slot, (_, _, song)) in songs.iter_mut().zip(keyed) {
        *slot = song;
    }
}

pub fn search_rank(song: &Song, query: &str) -> u8 {
    rank(song, &query.trim().to_lowercase())
}

fn rank(song: &Song, query: &str) -> u8 {
    let title = song.title.to_lowercase();
    if title == query {
        0
    } else if title.starts_with(query) {
        1
    } else if song.artist.to_lowercase() == query || song.album.to_lowercase() == query {
        2
    } else if title.contains(query) {
        3
    } else {
        4
    }
}

/// Navigation targets shared by browsing state and desktop presentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowsePage {
    Home,
    Library,
    Albums,
    Artists,
    Genres,
    Genre(String),
    Playlists,
    Search,
    Settings,
    Lyrics,
    Favorites,
    Recent,
    MostPlayed,
    RecentlyPlayed,
    Metadata(i64),
    BatchMetadata(Vec<i64>),
    LyricsEditor(i64),
    Playlist(i64),
    SmartPlaylist(String),
    Album(String, String),
    Artist(String),
    Queue,
    Folders,
    FolderBrowser,
    Folder(PathBuf),
    Listening,
    CheckUp,
    Issue(crate::checkup::Issue),
}

#[derive(Clone, Debug)]
pub enum BrowseRow {
    Song {
        song: Arc<Song>,
        entry: Option<i64>,
        queue_index: Option<usize>,
    },
    Group {
        title: String,
        subtitle: String,
        cover: Option<PathBuf>,
        page: BrowsePage,
    },
}

impl BrowseRow {
    fn song(song: Arc<Song>) -> Self {
        Self::Song {
            song,
            entry: None,
            queue_index: None,
        }
    }
}

/// Order collections by title, then by their secondary text for identical titles.
fn sort_groups(rows: &mut [BrowseRow]) {
    rows.sort_by_cached_key(|row| match row {
        BrowseRow::Group {
            title, subtitle, ..
        } => (natural_key(title), natural_key(subtitle)),
        BrowseRow::Song { .. } => Default::default(),
    });
}

/// Track count and first available cover of a collection.
#[derive(Default)]
struct Tally {
    count: usize,
    cover: Option<PathBuf>,
}

impl Tally {
    fn add(&mut self, song: &Song) {
        self.count += 1;
        if self.cover.is_none() {
            self.cover.clone_from(&song.cover);
        }
    }
}

/// Artist credits, split once per distinct pair of tags instead of once per song.
#[derive(Default)]
struct ArtistCredits<'a>(HashMap<(&'a str, &'a str), Vec<String>>);

impl<'a> ArtistCredits<'a> {
    fn of(&mut self, song: &'a Song) -> &[String] {
        self.0
            .entry((&song.artist, &song.album_artist))
            .or_insert_with(|| song.split_artists())
    }
}

/// Build a view without UI state, I/O, or mutation of the source library.
pub fn build_rows(
    snapshot: &Snapshot,
    page: &BrowsePage,
    query: &str,
    queue: &Queue,
    preferences: &Preferences,
) -> Vec<BrowseRow> {
    use BrowsePage as Page;
    use BrowseRow as Row;
    let mut rows = Vec::new();
    let songs = &snapshot.songs;
    let q = query.trim().to_lowercase();
    let words = Words::new(query);
    let by_id = || -> HashMap<i64, &Arc<Song>> { songs.iter().map(|s| (s.id, s)).collect() };
    match page {
        Page::FolderBrowser => {
            // Roots are library navigation only: browsing never walks arbitrary disk paths.
            for root in &snapshot.roots {
                let title = root
                    .file_name()
                    .unwrap_or(root.as_os_str())
                    .to_string_lossy()
                    .into_owned();
                if !q.is_empty()
                    && !title.to_lowercase().contains(&q)
                    && !root.to_string_lossy().to_lowercase().contains(&q)
                {
                    continue;
                }
                let mut count = 0usize;
                let mut cover = None;
                for s in songs.iter().filter(|s| s.path.starts_with(root)) {
                    count += 1;
                    if cover.is_none() {
                        cover = s.cover.clone();
                    }
                }
                rows.push(Row::Group {
                    title,
                    subtitle: format!("{} · {}", count_label(count, "song"), root.display()),
                    cover,
                    page: Page::Folder(root.clone()),
                });
            }
        }
        Page::Folder(folder) => {
            let mut children = BTreeMap::<PathBuf, (usize, Option<PathBuf>)>::new();
            let mut direct_songs = Vec::new();
            for song in songs {
                if let Ok(relative) = song.path.strip_prefix(folder) {
                    let parts: Vec<_> = relative.components().collect();
                    if parts.len() > 1 {
                        let entry = children.entry(folder.join(parts[0])).or_insert((0, None));
                        entry.0 += 1;
                        if entry.1.is_none() {
                            entry.1 = song.cover.clone();
                        }
                    } else if song.matches_words(&words) {
                        direct_songs.push(Arc::clone(song));
                    }
                }
            }
            sort_songs(&mut direct_songs, preferences.sort, preferences.descending);
            let mut folders: Vec<_> = children
                .into_iter()
                .filter(|(path, _)| {
                    q.is_empty()
                        || path
                            .file_name()
                            .is_some_and(|name| name.to_string_lossy().to_lowercase().contains(&q))
                })
                .map(|(path, (count, cover))| Row::Group {
                    title: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    subtitle: count_label(count, "song"),
                    cover,
                    page: Page::Folder(path),
                })
                .collect();
            sort_groups(&mut folders);
            folders.extend(direct_songs.into_iter().map(Row::song));
            return folders;
        }
        Page::Albums => {
            return album_rows(
                songs,
                &q,
                preferences.album_sort,
                preferences.albums_descending,
            );
        }
        Page::Artists => {
            let mut credits = ArtistCredits::default();
            let mut groups: HashMap<String, Tally> = HashMap::new();
            for song in songs {
                for artist in credits.of(song) {
                    if let Some(tally) = groups.get_mut(artist) {
                        tally.add(song);
                    } else {
                        groups.entry(artist.clone()).or_default().add(song);
                    }
                }
            }
            for (artist, tally) in groups {
                if !contains_lowercase(&artist, &q) {
                    continue;
                }
                rows.push(Row::Group {
                    title: artist.clone(),
                    subtitle: count_label(tally.count, "track"),
                    cover: snapshot
                        .artwork
                        .get(&format!("artist:{artist}"))
                        .cloned()
                        .or(tally.cover),
                    page: Page::Artist(artist),
                });
            }
            sort_groups(&mut rows);
        }
        Page::Genres => {
            let mut groups: BTreeMap<String, Tally> = BTreeMap::new();
            for song in songs {
                let genres = song.split_genres();
                if genres.is_empty() {
                    groups.entry("Unknown genre".into()).or_default().add(song);
                } else {
                    for genre in genres {
                        groups.entry(genre).or_default().add(song);
                    }
                }
            }
            for (genre, tally) in groups {
                if !contains_lowercase(&genre, &q) {
                    continue;
                }
                rows.push(Row::Group {
                    title: genre.clone(),
                    subtitle: count_label(tally.count, "track"),
                    cover: tally.cover,
                    page: Page::Genre(genre),
                });
            }
            sort_groups(&mut rows);
        }
        Page::Playlists => {
            let by_id = by_id();
            for pl in &snapshot.playlists {
                if !q.is_empty() && !pl.name.to_lowercase().contains(&q) {
                    continue;
                }
                rows.push(Row::Group {
                    title: pl.name.clone(),
                    subtitle: count_label(
                        pl.entries
                            .iter()
                            .filter(|e| by_id.contains_key(&e.song_id))
                            .count(),
                        "track",
                    ),
                    cover: snapshot
                        .artwork
                        .get(&format!("playlist:{}", pl.id))
                        .cloned()
                        .or_else(|| {
                            pl.entries
                                .iter()
                                .filter_map(|e| by_id.get(&e.song_id))
                                .find_map(|s| s.cover.clone())
                        }),
                    page: Page::Playlist(pl.id),
                });
            }
        }
        Page::SmartPlaylist(id) => {
            let all = crate::smart::all_smart_playlists(&preferences.smart_playlists);
            if let Some(sp) = all.iter().find(|p| p.id == *id) {
                let smart = crate::smart::Query::parse(&sp.query);
                let mut selected = smart.select(songs);
                selected.retain(|s| s.matches_words(&words));
                if !smart.is_ordered() {
                    sort_songs(&mut selected, preferences.sort, preferences.descending);
                }
                rows = selected.into_iter().map(Row::song).collect();
            }
        }
        Page::Search => {
            if q.is_empty() {
                return rows;
            }
            let mut credits = ArtistCredits::default();
            // `None` marks names already checked that do not match.
            let mut albums: BTreeMap<(&str, &str), Option<Tally>> = BTreeMap::new();
            let mut artists: BTreeMap<String, Option<PathBuf>> = BTreeMap::new();
            for song in songs {
                if let Some(tally) = albums
                    .entry((&song.album, &song.album_artist))
                    .or_insert_with(|| {
                        contains_lowercase(&format!("{} {}", song.album, song.album_artist), &q)
                            .then(Tally::default)
                    })
                {
                    tally.add(song);
                }
                for artist in credits.of(song) {
                    if contains_lowercase(artist, &q) {
                        let cover = artists.entry(artist.clone()).or_insert_with(|| {
                            snapshot.artwork.get(&format!("artist:{artist}")).cloned()
                        });
                        if cover.is_none() {
                            cover.clone_from(&song.cover);
                        }
                    }
                }
            }
            for (artist, cover) in artists {
                rows.push(Row::Group {
                    title: artist.clone(),
                    subtitle: "Artist".into(),
                    cover,
                    page: Page::Artist(artist),
                });
            }
            sort_groups(&mut rows);
            let mut matching: Vec<_> = albums
                .into_iter()
                .filter_map(|((album, artist), tally)| {
                    Some(Row::Group {
                        title: album.to_owned(),
                        subtitle: format!("Album · {artist}"),
                        cover: tally?.cover,
                        page: Page::Album(album.to_owned(), artist.to_owned()),
                    })
                })
                .collect();
            sort_groups(&mut matching);
            rows.extend(matching);
            let smart = crate::smart::Query::parse(query);
            let mut selected = smart.select(songs);
            if !smart.is_ordered() {
                selected.sort_by_cached_key(|s| (rank(s, &q), natural_key(&s.title)));
            }
            rows.extend(selected.into_iter().map(Row::song));
        }
        Page::Playlist(id) => {
            let by_id = by_id();
            if let Some(pl) = snapshot.playlists.iter().find(|pl| pl.id == *id) {
                for entry in &pl.entries {
                    if let Some(song) = by_id
                        .get(&entry.song_id)
                        .filter(|s| s.matches_words(&words))
                    {
                        rows.push(Row::Song {
                            song: Arc::clone(song),
                            entry: Some(entry.id),
                            queue_index: None,
                        });
                    }
                }
            }
        }
        Page::Queue => {
            for (index, song) in queue.ordered().into_iter().enumerate() {
                if song.matches_words(&words) {
                    rows.push(Row::Song {
                        song,
                        entry: None,
                        queue_index: Some(index),
                    });
                }
            }
        }
        Page::Issue(issue) => {
            rows = issue
                .find(songs)
                .into_iter()
                .filter(|s| s.matches_words(&words))
                .map(Row::song)
                .collect();
        }
        Page::Home
        | Page::Listening
        | Page::CheckUp
        | Page::Folders
        | Page::Settings
        | Page::Lyrics
        | Page::Metadata(_)
        | Page::BatchMetadata(_)
        | Page::LyricsEditor(_) => {}
        page => {
            let mut selected: Vec<_> = songs
                .iter()
                .filter(|s| s.matches_words(&words))
                .filter(|s| match page {
                    Page::Favorites => s.favorite,
                    Page::MostPlayed => s.play_count > 0,
                    Page::RecentlyPlayed => s.last_played.is_some(),
                    Page::Album(album, artist) => s.album == *album && s.album_artist == *artist,
                    Page::Artist(artist) => s.has_artist(artist),
                    Page::Genre(genre) => {
                        let genres = s.split_genres();
                        (genre == "Unknown genre" && genres.is_empty())
                            || genres.iter().any(|g| g.eq_ignore_ascii_case(genre))
                    }
                    _ => true,
                })
                .cloned()
                .collect();
            match page {
                Page::RecentlyPlayed => {
                    selected.sort_by_key(|s| std::cmp::Reverse((s.last_played, s.id)))
                }
                Page::Recent => selected.sort_by_key(|s| std::cmp::Reverse((s.added_at, s.id))),
                Page::MostPlayed => selected.sort_by_key(|s| std::cmp::Reverse(s.play_count)),
                Page::Album(..) => selected
                    .sort_by_key(|s| (s.disc.unwrap_or(1), s.track.unwrap_or(0), s.title.clone())),
                _ => sort_songs(&mut selected, preferences.sort, preferences.descending),
            }
            rows = selected.into_iter().map(Row::song).collect();
        }
    }
    rows
}

/// Tracks in visible order, preserving duplicate playlist and queue entries.
pub fn visible_songs(rows: &[BrowseRow]) -> Vec<Arc<Song>> {
    rows.iter()
        .filter_map(|row| match row {
            BrowseRow::Song { song, .. } => Some(Arc::clone(song)),
            _ => None,
        })
        .collect()
}

/// Map a mixed result row to its position in the playable tracks.
pub fn song_index(rows: &[BrowseRow], index: usize) -> Option<usize> {
    matches!(rows.get(index), Some(BrowseRow::Song { .. })).then(|| {
        rows[..index]
            .iter()
            .filter(|row| matches!(row, BrowseRow::Song { .. }))
            .count()
    })
}

/// A bounded shelf of local collections for the library home page.
#[derive(Clone, Debug)]
pub struct HomeSection {
    pub title: &'static str,
    pub page: BrowsePage,
    pub rows: Vec<BrowseRow>,
}

pub fn home_sections(snapshot: &Snapshot) -> Vec<HomeSection> {
    #[derive(Default)]
    struct Shelf {
        cover: Option<PathBuf>,
        added: (i64, i64),
        plays: u64,
    }
    let mut albums: BTreeMap<(&str, &str), Shelf> = BTreeMap::new();
    for song in &snapshot.songs {
        let shelf = albums.entry((&song.album, &song.album_artist)).or_default();
        if shelf.cover.is_none() {
            shelf.cover.clone_from(&song.cover);
        }
        shelf.added = shelf.added.max((song.added_at, song.id));
        shelf.plays += u64::from(song.play_count);
    }
    let mut recent: Vec<_> = albums
        .iter()
        .map(|(album, shelf)| (shelf.added, album))
        .collect();
    let mut rotation: Vec<_> = albums
        .iter()
        .filter(|(_, shelf)| shelf.plays > 0)
        .map(|(album, shelf)| (shelf.plays, album))
        .collect();
    let row = |key: &(&str, &str)| BrowseRow::Group {
        title: key.0.to_owned(),
        subtitle: key.1.to_owned(),
        cover: albums.get(key).and_then(|shelf| shelf.cover.clone()),
        page: BrowsePage::Album(key.0.to_owned(), key.1.to_owned()),
    };
    recent.sort_by_key(|(added, _)| std::cmp::Reverse(*added));
    rotation.sort_by_key(|(plays, _)| std::cmp::Reverse(*plays));
    let mut sections = vec![
        HomeSection {
            title: "Recently added",
            page: BrowsePage::Recent,
            rows: recent.iter().take(8).map(|(_, key)| row(key)).collect(),
        },
        HomeSection {
            title: "In your rotation",
            page: BrowsePage::MostPlayed,
            rows: rotation.iter().take(8).map(|(_, key)| row(key)).collect(),
        },
    ];
    sections.push(HomeSection {
        title: "Made by you",
        page: BrowsePage::Playlists,
        rows: build_rows(
            snapshot,
            &BrowsePage::Playlists,
            "",
            &Queue::default(),
            &Preferences::default(),
        )
        .into_iter()
        .take(8)
        .collect(),
    });
    sections.retain(|section| !section.rows.is_empty());
    sections
}

/// Library-wide counts and shelves, computed once per snapshot instead of on every frame.
#[derive(Clone, Debug, Default)]
pub struct Overview {
    pub albums: usize,
    pub lossless: usize,
    pub hires: usize,
    pub favorites: usize,
    /// Up to four covers per playlist for its collage.
    pub playlist_covers: HashMap<i64, Vec<Option<PathBuf>>>,
    pub home: Vec<HomeSection>,
}

impl Overview {
    pub fn new(snapshot: &Snapshot) -> Self {
        let by_id: HashMap<i64, &Arc<Song>> = snapshot.songs.iter().map(|s| (s.id, s)).collect();
        let count = |test: fn(&Song) -> bool| snapshot.songs.iter().filter(|s| test(s)).count();
        Self {
            albums: snapshot
                .songs
                .iter()
                .map(|s| (&s.album, &s.album_artist))
                .collect::<HashSet<_>>()
                .len(),
            lossless: count(Song::is_lossless),
            hires: count(Song::is_hires),
            favorites: count(|song| song.favorite),
            playlist_covers: snapshot
                .playlists
                .iter()
                .map(|playlist| {
                    let covers = playlist
                        .entries
                        .iter()
                        .filter_map(|entry| by_id.get(&entry.song_id))
                        .take(4)
                        .map(|song| song.cover.clone())
                        .collect();
                    (playlist.id, covers)
                })
                .collect(),
            home: home_sections(snapshot),
        }
    }
}

fn album_rows<'a>(
    songs: impl IntoIterator<Item = &'a Arc<Song>>,
    lowercase_query: &str,
    sort: AlbumSort,
    descending: bool,
) -> Vec<BrowseRow> {
    #[derive(Default)]
    struct Album {
        tally: Tally,
        year: Option<u32>,
        added: i64,
    }
    let mut groups: HashMap<(&str, &str), Album> = HashMap::new();
    for song in songs {
        let album = groups.entry((&song.album, &song.album_artist)).or_default();
        album.tally.add(song);
        album.year = album.year.max(song.year);
        album.added = album.added.max(song.added_at);
    }
    let mut albums: Vec<_> = groups
        .into_iter()
        .filter(|((title, artist), _)| {
            lowercase_query.is_empty()
                || contains_lowercase(&format!("{title} {artist}"), lowercase_query)
        })
        .map(|((title, artist), album)| {
            let keys = (natural_key(title), natural_key(artist));
            (keys, title, artist, album)
        })
        .collect();
    albums.sort_by(
        |((title_a, artist_a), raw_a, by_a, a), ((title_b, artist_b), raw_b, by_b, b)| {
            let order = match sort {
                AlbumSort::Title => std::cmp::Ordering::Equal,
                AlbumSort::Artist => artist_a.cmp(artist_b).then(a.year.cmp(&b.year)),
                AlbumSort::Year => a.year.cmp(&b.year),
                AlbumSort::Added => a.added.cmp(&b.added),
            }
            .then_with(|| title_a.cmp(title_b))
            .then_with(|| artist_a.cmp(artist_b))
            // Titles that differ only by case still need a stable order.
            .then_with(|| (raw_a, by_a).cmp(&(raw_b, by_b)));
            if descending { order.reverse() } else { order }
        },
    );
    albums
        .into_iter()
        .map(|(_, title, artist, album)| BrowseRow::Group {
            title: title.to_owned(),
            subtitle: format!("{artist} · {}", count_label(album.tally.count, "track")),
            cover: album.tally.cover,
            page: BrowsePage::Album(title.to_owned(), artist.to_owned()),
        })
        .collect()
}

/// Include albums containing the selected performer, including compilation records.
pub fn artist_albums(snapshot: &Snapshot, artist: &str) -> Vec<BrowseRow> {
    let albums: HashSet<_> = snapshot
        .songs
        .iter()
        .filter(|song| {
            crate::model::split_multi_value(&song.artist)
                .iter()
                .any(|a| a.eq_ignore_ascii_case(artist))
        })
        .map(|song| (&song.album, &song.album_artist))
        .collect();
    album_rows(
        snapshot
            .songs
            .iter()
            .filter(|song| albums.contains(&(&song.album, &song.album_artist))),
        "",
        AlbumSort::Title,
        false,
    )
}
