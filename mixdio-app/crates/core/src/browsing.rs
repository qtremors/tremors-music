// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use crate::{
    model::{Snapshot, Song, count_label},
    queue::Queue,
    settings::Preferences,
    text::{Words, contains_lowercase, natural_key},
    views::{GroupLabel, PageView, SortKey, ViewKind, sort_collections, sort_songs},
};
use std::hash::{Hash as _, Hasher as _};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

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
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
        stats: GroupStats,
    },
    /// Title of the entries that follow, such as a disc or a kind of search result.
    Heading(String),
}

/// Totals of a collection, for ordering and for the columns of a collection list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroupStats {
    pub tracks: usize,
    /// Distinct albums. Counted for artists, genres, and folders only.
    pub albums: usize,
    pub duration: f64,
    pub plays: u64,
    pub size: u64,
    /// Most recent addition and play.
    pub added: i64,
    pub last_played: Option<i64>,
    /// Latest release year, and the first genre found.
    pub year: Option<u32>,
    pub genre: String,
}

impl GroupStats {
    fn add(&mut self, song: &Song) {
        self.tracks += 1;
        self.duration += song.duration;
        self.plays += u64::from(song.play_count);
        self.size += song.details.file_size;
        self.added = self.added.max(song.added_at);
        self.last_played = self.last_played.max(song.last_played);
        self.year = self.year.max(song.year);
        if self.genre.is_empty() && !song.genre.is_empty() {
            self.genre.clone_from(&song.genre);
        }
    }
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

/// Order collections as a page asks. The artist of an album is in its page, not its subtitle.
fn sort_groups(rows: &mut [BrowseRow], view: PageView) {
    sort_collections(rows, view.sort, view.descending, |row| match row {
        BrowseRow::Group {
            title,
            subtitle,
            page,
            stats,
            ..
        } => {
            let artist = match page {
                BrowsePage::Album(_, artist) => artist,
                _ => subtitle,
            };
            Some((GroupLabel { title, artist }, stats))
        }
        BrowseRow::Song { .. } | BrowseRow::Heading(_) => None,
    });
}

/// Order collections that accompany tracks, such as search results, by name.
fn sort_by_name(rows: &mut [BrowseRow]) {
    let view = PageView {
        sort: SortKey::Title,
        descending: false,
        ..ViewKind::Albums.default_view()
    };
    sort_groups(rows, view);
}

/// Totals and first available cover of a collection.
#[derive(Default)]
struct Tally<'a> {
    stats: GroupStats,
    cover: Option<PathBuf>,
    albums: HashSet<(&'a str, &'a str)>,
}

impl<'a> Tally<'a> {
    fn add(&mut self, song: &'a Song) {
        self.stats.add(song);
        if self.cover.is_none() {
            self.cover.clone_from(&song.cover);
        }
    }

    fn add_with_album(&mut self, song: &'a Song) {
        self.add(song);
        if self.albums.insert((&song.album, &song.album_artist)) {
            self.stats.albums += 1;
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
    let view = ViewKind::of(page).map_or_else(
        || ViewKind::Songs.default_view(),
        |kind| preferences.view(kind),
    );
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
                let mut tally = Tally::default();
                for song in songs.iter().filter(|s| s.path.starts_with(root)) {
                    tally.add_with_album(song);
                }
                rows.push(Row::Group {
                    title,
                    subtitle: format!(
                        "{} · {}",
                        count_label(tally.stats.tracks, "track"),
                        root.display()
                    ),
                    cover: tally.cover,
                    page: Page::Folder(root.clone()),
                    stats: tally.stats,
                });
            }
            sort_groups(&mut rows, view);
        }
        Page::Folder(folder) => {
            let mut children = BTreeMap::<PathBuf, Tally>::new();
            let mut direct_songs = Vec::new();
            for song in songs {
                if let Ok(relative) = song.path.strip_prefix(folder) {
                    let parts: Vec<_> = relative.components().collect();
                    if parts.len() > 1 {
                        children
                            .entry(folder.join(parts[0]))
                            .or_default()
                            .add_with_album(song);
                    } else if song.matches_words(&words) {
                        direct_songs.push(Arc::clone(song));
                    }
                }
            }
            sort_songs(&mut direct_songs, view.sort, view.descending);
            let mut folders: Vec<_> = children
                .into_iter()
                .filter(|(path, _)| {
                    q.is_empty()
                        || path
                            .file_name()
                            .is_some_and(|name| name.to_string_lossy().to_lowercase().contains(&q))
                })
                .map(|(path, tally)| Row::Group {
                    title: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    subtitle: count_label(tally.stats.tracks, "track"),
                    cover: tally.cover,
                    page: Page::Folder(path),
                    stats: tally.stats,
                })
                .collect();
            sort_groups(&mut folders, view);
            folders.extend(direct_songs.into_iter().map(Row::song));
            return folders;
        }
        Page::Albums => {
            return album_rows(songs, &q, view);
        }
        Page::Artists => {
            let mut credits = ArtistCredits::default();
            let mut groups: HashMap<String, Tally> = HashMap::new();
            for song in songs {
                for artist in credits.of(song) {
                    if let Some(tally) = groups.get_mut(artist) {
                        tally.add_with_album(song);
                    } else {
                        let tally = groups.entry(artist.clone()).or_default();
                        tally.add_with_album(song);
                    }
                }
            }
            for (artist, tally) in groups {
                if !contains_lowercase(&artist, &q) {
                    continue;
                }
                rows.push(Row::Group {
                    title: artist.clone(),
                    subtitle: count_label(tally.stats.tracks, "track"),
                    cover: snapshot
                        .artwork
                        .get(&format!("artist:{artist}"))
                        .cloned()
                        .or(tally.cover),
                    page: Page::Artist(artist),
                    stats: tally.stats,
                });
            }
            sort_groups(&mut rows, view);
        }
        Page::Genres => {
            let mut groups: BTreeMap<String, Tally> = BTreeMap::new();
            for song in songs {
                let genres = song.split_genres();
                if genres.is_empty() {
                    groups
                        .entry("Unknown genre".into())
                        .or_default()
                        .add_with_album(song);
                } else {
                    for genre in genres {
                        groups.entry(genre).or_default().add_with_album(song);
                    }
                }
            }
            for (genre, tally) in groups {
                if !contains_lowercase(&genre, &q) {
                    continue;
                }
                rows.push(Row::Group {
                    title: genre.clone(),
                    subtitle: count_label(tally.stats.tracks, "track"),
                    cover: tally.cover,
                    page: Page::Genre(genre),
                    stats: tally.stats,
                });
            }
            sort_groups(&mut rows, view);
        }
        Page::Playlists => {
            let by_id = by_id();
            for pl in &snapshot.playlists {
                if !q.is_empty() && !pl.name.to_lowercase().contains(&q) {
                    continue;
                }
                let mut tally = Tally::default();
                for song in pl.entries.iter().filter_map(|e| by_id.get(&e.song_id)) {
                    tally.add(song);
                }
                rows.push(Row::Group {
                    title: pl.name.clone(),
                    subtitle: count_label(tally.stats.tracks, "track"),
                    cover: snapshot
                        .artwork
                        .get(&format!("playlist:{}", pl.id))
                        .cloned()
                        .or(tally.cover),
                    page: Page::Playlist(pl.id),
                    stats: tally.stats,
                });
            }
            if view.sort == SortKey::Default {
                // The library lists playlists by name; their ids follow the order of creation.
                rows.sort_by_key(|row| match row {
                    Row::Group {
                        page: Page::Playlist(id),
                        ..
                    } => *id,
                    _ => 0,
                });
                if view.descending {
                    rows.reverse();
                }
            } else {
                sort_groups(&mut rows, view);
            }
        }
        Page::SmartPlaylist(id) => {
            let all = crate::smart::all_smart_playlists(&preferences.smart_playlists);
            if let Some(sp) = all.iter().find(|p| p.id == *id) {
                let smart = crate::smart::Query::parse(&sp.query);
                let mut selected = smart.select(songs);
                selected.retain(|s| s.matches_words(&words));
                if view.sort == SortKey::Default && !smart.is_ordered() {
                    sort_songs(&mut selected, SortKey::Title, view.descending);
                } else {
                    reorder(&mut selected, view);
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
                    stats: GroupStats::default(),
                });
            }
            sort_by_name(&mut rows);
            let mut matching: Vec<_> = albums
                .into_iter()
                .filter_map(|((album, artist), tally)| {
                    let tally = tally?;
                    Some(Row::Group {
                        title: album.to_owned(),
                        subtitle: format!("Album · {artist}"),
                        cover: tally.cover,
                        page: Page::Album(album.to_owned(), artist.to_owned()),
                        stats: tally.stats,
                    })
                })
                .collect();
            sort_by_name(&mut matching);
            rows.extend(matching);
            for (page, limited) in [(Page::Playlists, false), (Page::Genres, true)] {
                // These pages already know how to find their entries by name.
                let mut found = build_rows(snapshot, &page, query, queue, preferences);
                if limited {
                    found.retain(
                        |row| !matches!(row, Row::Group { title, .. } if title == "Unknown genre"),
                    );
                }
                for row in &mut found {
                    if let Row::Group { subtitle, .. } = row {
                        let kind = if limited { "Genre" } else { "Playlist" };
                        *subtitle = format!("{kind} · {subtitle}");
                    }
                }
                sort_by_name(&mut found);
                rows.extend(found);
            }
            let smart = crate::smart::Query::parse(query);
            let mut selected = smart.select(songs);
            if view.sort == SortKey::Default && !smart.is_ordered() {
                selected.sort_by_cached_key(|s| (rank(s, &q), natural_key(&s.title)));
            }
            reorder(&mut selected, view);
            rows.extend(selected.into_iter().map(Row::song));
        }
        Page::Playlist(id) => {
            let by_id = by_id();
            if let Some(pl) = snapshot.playlists.iter().find(|pl| pl.id == *id) {
                let mut entries: Vec<_> = pl
                    .entries
                    .iter()
                    .filter_map(|entry| Some((entry.id, *by_id.get(&entry.song_id)?)))
                    .filter(|(_, song)| song.matches_words(&words))
                    .collect();
                match view.sort {
                    SortKey::Default if view.descending => entries.reverse(),
                    SortKey::Default => {}
                    _ => {
                        // A playlist can hold a track twice, so sort tracks and match entries up.
                        let mut songs: Vec<_> =
                            entries.iter().map(|(_, song)| Arc::clone(song)).collect();
                        songs.sort_unstable_by_key(|song| song.id);
                        songs.dedup_by_key(|song| song.id);
                        sort_songs(&mut songs, view.sort, view.descending);
                        let place: HashMap<i64, usize> = songs
                            .iter()
                            .enumerate()
                            .map(|(place, song)| (song.id, place))
                            .collect();
                        entries.sort_by_key(|(_, song)| place[&song.id]);
                    }
                }
                rows.extend(entries.into_iter().map(|(entry, song)| Row::Song {
                    song: Arc::clone(song),
                    entry: Some(entry),
                    queue_index: None,
                }));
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
            let mut found = issue.find(songs);
            found.retain(|s| s.matches_words(&words));
            reorder(&mut found, view);
            rows = found.into_iter().map(Row::song).collect();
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
            if matches!(page, Page::Album(..)) && view.sort == SortKey::Default {
                selected.sort_by_cached_key(|s| {
                    (
                        s.disc.unwrap_or(1),
                        s.track.unwrap_or(0),
                        natural_key(&s.title),
                    )
                });
                if view.descending {
                    selected.reverse();
                }
            } else {
                sort_songs(&mut selected, view.sort, view.descending);
            }
            rows = selected.into_iter().map(Row::song).collect();
        }
    }
    rows
}

/// Apply a chosen order to tracks that already have one of their own.
fn reorder(songs: &mut [Arc<Song>], view: PageView) {
    match view.sort {
        SortKey::Default if view.descending => songs.reverse(),
        SortKey::Default => {}
        key => sort_songs(songs, key, view.descending),
    }
}

/// Title the discs of an album in its own order, and the kinds of search results.
pub fn add_headings(rows: Vec<BrowseRow>, page: &BrowsePage, sort: SortKey) -> Vec<BrowseRow> {
    let discs = matches!(page, BrowsePage::Album(..)) && sort == SortKey::Default;
    let heading = |row: &BrowseRow| -> Option<String> {
        match (page, row) {
            (BrowsePage::Search, BrowseRow::Song { .. }) => Some("Songs".into()),
            (BrowsePage::Search, BrowseRow::Group { page, .. }) => Some(
                match page {
                    BrowsePage::Artist(_) => "Artists",
                    BrowsePage::Album(..) => "Albums",
                    BrowsePage::Playlist(_) => "Playlists",
                    _ => "Genres",
                }
                .into(),
            ),
            (_, BrowseRow::Song { song, .. }) if discs => {
                Some(format!("Disc {}", song.disc.unwrap_or(1)))
            }
            _ => None,
        }
    };
    let titles: Vec<_> = rows.iter().map(heading).collect();
    // One disc needs no title.
    if titles.iter().all(Option::is_none) || (discs && titles.windows(2).all(|w| w[0] == w[1])) {
        return rows;
    }
    let mut last = None;
    let mut titled = Vec::with_capacity(rows.len() + 5);
    for (row, title) in rows.into_iter().zip(titles) {
        if title != last {
            titled.extend(title.clone().map(BrowseRow::Heading));
            last = title;
        }
        titled.push(row);
    }
    titled
}

/// Page of the first artist credited on a track. Tags can name several.
pub fn artist_page(song: &Song) -> BrowsePage {
    BrowsePage::Artist(song.split_artists().swap_remove(0))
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

/// Collections on each shelf of the home page.
pub const SHELF: usize = 20;

/// Shelves for the home page, most personal first. `day` chooses the daily picks, which stay the
/// same until it changes.
pub fn home_sections(snapshot: &Snapshot, day: u64) -> Vec<HomeSection> {
    #[derive(Default)]
    struct Album {
        cover: Option<PathBuf>,
        added: (i64, i64),
        played: Option<i64>,
        plays: u64,
    }
    type Key<'a> = (&'a str, &'a str);
    let mut albums: BTreeMap<Key, Album> = BTreeMap::new();
    for song in &snapshot.songs {
        let album = albums.entry((&song.album, &song.album_artist)).or_default();
        if album.cover.is_none() {
            album.cover.clone_from(&song.cover);
        }
        album.added = album.added.max((song.added_at, song.id));
        album.played = album.played.max(song.last_played);
        album.plays += u64::from(song.play_count);
    }
    /// The first albums by a value, leaving out those without one.
    fn first<'a, T: Ord>(
        albums: &BTreeMap<Key<'a>, Album>,
        value: impl Fn(&Key<'a>, &Album) -> Option<T>,
    ) -> Vec<Key<'a>> {
        let mut found: Vec<_> = albums
            .iter()
            .filter_map(|(key, album)| Some((std::cmp::Reverse(value(key, album)?), *key)))
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found.truncate(SHELF);
        found.into_iter().map(|(_, key)| key).collect()
    }
    let played = first(&albums, |_, album| album.played);
    let recent = first(&albums, |_, album| Some(album.added));
    let rotation = first(&albums, |_, album| (album.plays > 0).then_some(album.plays));
    // Something else than what the other shelves already show.
    let picks = first(&albums, |key, _| {
        (!recent.contains(key) && !played.contains(key)).then(|| {
            let mut hasher = std::hash::DefaultHasher::new();
            (day, key).hash(&mut hasher);
            hasher.finish()
        })
    });
    let mut sections: Vec<HomeSection> = Vec::new();
    let mut shown: Vec<Vec<Key>> = Vec::new();
    for (title, page, keys) in [
        ("Jump back in", BrowsePage::RecentlyPlayed, played),
        ("Recently added", BrowsePage::Recent, recent),
        ("Picked for today", BrowsePage::Albums, picks),
        ("In your rotation", BrowsePage::MostPlayed, rotation),
    ] {
        // In a small collection, shelves would repeat each other.
        let mut same = keys.clone();
        same.sort_unstable();
        if keys.is_empty() || shown.contains(&same) {
            continue;
        }
        shown.push(same);
        let rows = keys
            .iter()
            .map(|key| BrowseRow::Group {
                title: key.0.to_owned(),
                subtitle: key.1.to_owned(),
                cover: albums.get(key).and_then(|album| album.cover.clone()),
                page: BrowsePage::Album(key.0.to_owned(), key.1.to_owned()),
                stats: GroupStats::default(),
            })
            .collect();
        sections.push(HomeSection { title, page, rows });
    }
    let build = |page: &BrowsePage| {
        build_rows(
            snapshot,
            page,
            "",
            &Queue::default(),
            &Preferences::default(),
        )
    };
    let mut artists = build(&BrowsePage::Artists);
    artists.sort_by_cached_key(|row| match row {
        BrowseRow::Group { stats, .. } => std::cmp::Reverse((stats.plays, stats.tracks)),
        _ => std::cmp::Reverse((0, 0)),
    });
    for (title, page, mut rows) in [
        ("Your artists", BrowsePage::Artists, artists),
        (
            "Made by you",
            BrowsePage::Playlists,
            build(&BrowsePage::Playlists),
        ),
    ] {
        rows.truncate(SHELF);
        if !rows.is_empty() {
            sections.push(HomeSection { title, page, rows });
        }
    }
    sections
}

/// Days since 1970, to change the daily picks.
fn today() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs() / (24 * 60 * 60))
}

/// Library-wide counts and shelves, computed once per snapshot instead of on every frame.
#[derive(Clone, Debug, Default)]
pub struct Overview {
    pub albums: usize,
    pub lossless: usize,
    pub hires: usize,
    pub favorites: usize,
    /// Four different covers per playlist for its collage. Playlists with fewer are left out.
    pub playlist_covers: HashMap<i64, [PathBuf; 4]>,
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
                .filter_map(|playlist| {
                    let mut covers: Vec<&PathBuf> = Vec::with_capacity(4);
                    for entry in &playlist.entries {
                        if let Some(cover) = by_id
                            .get(&entry.song_id)
                            .and_then(|song| song.cover.as_ref())
                            && !covers.contains(&cover)
                        {
                            covers.push(cover);
                            if covers.len() == 4 {
                                break;
                            }
                        }
                    }
                    let covers = <[&PathBuf; 4]>::try_from(covers).ok()?;
                    Some((playlist.id, covers.map(PathBuf::clone)))
                })
                .collect(),
            home: home_sections(snapshot, today()),
        }
    }
}

fn album_rows<'a>(
    songs: impl IntoIterator<Item = &'a Arc<Song>>,
    lowercase_query: &str,
    view: PageView,
) -> Vec<BrowseRow> {
    let mut groups: HashMap<(&str, &str), Tally> = HashMap::new();
    for song in songs {
        let album = groups.entry((&song.album, &song.album_artist)).or_default();
        album.add(song);
    }
    let mut albums: Vec<_> = groups
        .into_iter()
        .filter(|((title, artist), _)| {
            lowercase_query.is_empty()
                || contains_lowercase(&format!("{title} {artist}"), lowercase_query)
        })
        .map(|((title, artist), album)| BrowseRow::Group {
            title: title.to_owned(),
            subtitle: format!("{artist} · {}", count_label(album.stats.tracks, "track")),
            cover: album.cover,
            page: BrowsePage::Album(title.to_owned(), artist.to_owned()),
            stats: album.stats,
        })
        .collect();
    sort_groups(&mut albums, view);
    albums
}

/// Include albums containing the selected performer, including compilation records.
pub fn artist_albums(snapshot: &Snapshot, artist: &str, view: PageView) -> Vec<BrowseRow> {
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
        view,
    )
}
