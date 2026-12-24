// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! How each kind of page lays out and orders its content. Choices are remembered per kind, so
//! albums can stay a wall of covers while playlists stay a compact list.

use crate::{
    browsing::{BrowsePage, GroupStats},
    model::Song,
    text::natural_key,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::{cmp::Ordering, collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    LargeGrid,
    #[default]
    Grid,
    SmallGrid,
    List,
    Compact,
}

impl Layout {
    pub const ALL: [Self; 5] = [
        Self::LargeGrid,
        Self::Grid,
        Self::SmallGrid,
        Self::List,
        Self::Compact,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LargeGrid => "Large covers",
            Self::Grid => "Covers",
            Self::SmallGrid => "Small covers",
            Self::List => "List",
            Self::Compact => "Compact list",
        }
    }

    pub fn is_grid(self) -> bool {
        matches!(self, Self::LargeGrid | Self::Grid | Self::SmallGrid)
    }
}

/// Everything a page can be ordered by. Each kind of page offers the keys that make sense for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SortKey {
    /// The page's own order, such as a playlist's or an album's.
    #[default]
    Default,
    Title,
    Artist,
    AlbumArtist,
    Album,
    Genre,
    Composer,
    Year,
    Duration,
    Added,
    LastPlayed,
    Plays,
    Favorite,
    Quality,
    Bitrate,
    Format,
    Size,
    Path,
    Tracks,
    Albums,
}

const SONG_KEYS: [SortKey; 18] = [
    SortKey::Default,
    SortKey::Title,
    SortKey::Artist,
    SortKey::Album,
    SortKey::AlbumArtist,
    SortKey::Genre,
    SortKey::Composer,
    SortKey::Year,
    SortKey::Duration,
    SortKey::Added,
    SortKey::LastPlayed,
    SortKey::Plays,
    SortKey::Favorite,
    SortKey::Quality,
    SortKey::Bitrate,
    SortKey::Format,
    SortKey::Size,
    SortKey::Path,
];

const ALBUM_KEYS: [SortKey; 10] = [
    SortKey::Title,
    SortKey::Artist,
    SortKey::Genre,
    SortKey::Year,
    SortKey::Added,
    SortKey::LastPlayed,
    SortKey::Plays,
    SortKey::Tracks,
    SortKey::Duration,
    SortKey::Size,
];

const GROUP_KEYS: [SortKey; 8] = [
    SortKey::Title,
    SortKey::Albums,
    SortKey::Tracks,
    SortKey::Duration,
    SortKey::Plays,
    SortKey::LastPlayed,
    SortKey::Added,
    SortKey::Size,
];

const PLAYLIST_KEYS: [SortKey; 8] = [
    SortKey::Default,
    SortKey::Title,
    SortKey::Tracks,
    SortKey::Duration,
    SortKey::Plays,
    SortKey::LastPlayed,
    SortKey::Added,
    SortKey::Size,
];

impl SortKey {
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default order",
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::AlbumArtist => "Album artist",
            Self::Album => "Album",
            Self::Genre => "Genre",
            Self::Composer => "Composer",
            Self::Year => "Year",
            Self::Duration => "Length",
            Self::Added => "Date added",
            Self::LastPlayed => "Last played",
            Self::Plays => "Play count",
            Self::Favorite => "Favorites",
            Self::Quality => "Sound quality",
            Self::Bitrate => "Bitrate",
            Self::Format => "File format",
            Self::Size => "File size",
            Self::Path => "File location",
            Self::Tracks => "Number of tracks",
            Self::Albums => "Number of albums",
        }
    }

    fn is_text(self) -> bool {
        matches!(
            self,
            Self::Title
                | Self::Artist
                | Self::AlbumArtist
                | Self::Album
                | Self::Genre
                | Self::Composer
                | Self::Format
                | Self::Path
        )
    }

    /// The direction people usually want first: names from A, everything else from the top.
    pub fn starts_descending(self) -> bool {
        !self.is_text() && self != Self::Default
    }

    /// What ascending and descending mean for this key, in that order.
    pub fn directions(self) -> (&'static str, &'static str) {
        match self {
            Self::Default => ("Normal", "Reversed"),
            Self::Year | Self::Added => ("Oldest first", "Newest first"),
            Self::LastPlayed => ("Longest ago first", "Most recent first"),
            Self::Duration => ("Shortest first", "Longest first"),
            Self::Size => ("Smallest first", "Largest first"),
            Self::Plays => ("Least played first", "Most played first"),
            Self::Tracks | Self::Albums => ("Fewest first", "Most first"),
            Self::Quality | Self::Bitrate => ("Lowest first", "Highest first"),
            Self::Favorite => ("Favorites last", "Favorites first"),
            _ => ("A to Z", "Z to A"),
        }
    }
}

/// Pages that share a layout and order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ViewKind {
    Songs,
    Favorites,
    Recent,
    MostPlayed,
    RecentlyPlayed,
    Albums,
    Album,
    Artists,
    ArtistAlbums,
    ArtistSongs,
    Genres,
    Genre,
    Playlists,
    Playlist,
    SmartMix,
    Queue,
    Search,
    Folders,
    Folder,
    CheckUp,
}

impl ViewKind {
    pub const ALL: [Self; 20] = [
        Self::Songs,
        Self::Favorites,
        Self::Recent,
        Self::MostPlayed,
        Self::RecentlyPlayed,
        Self::Albums,
        Self::Album,
        Self::Artists,
        Self::ArtistAlbums,
        Self::ArtistSongs,
        Self::Genres,
        Self::Genre,
        Self::Playlists,
        Self::Playlist,
        Self::SmartMix,
        Self::Queue,
        Self::Search,
        Self::Folders,
        Self::Folder,
        Self::CheckUp,
    ];

    /// The kind of a page, or `None` when it does not list music. An artist's page has two:
    /// this returns the songs, and [`ViewKind::ArtistAlbums`] covers the albums tab.
    pub fn of(page: &BrowsePage) -> Option<Self> {
        Some(match page {
            BrowsePage::Library => Self::Songs,
            BrowsePage::Favorites => Self::Favorites,
            BrowsePage::Recent => Self::Recent,
            BrowsePage::MostPlayed => Self::MostPlayed,
            BrowsePage::RecentlyPlayed => Self::RecentlyPlayed,
            BrowsePage::Albums => Self::Albums,
            BrowsePage::Album(..) => Self::Album,
            BrowsePage::Artists => Self::Artists,
            BrowsePage::Artist(_) => Self::ArtistSongs,
            BrowsePage::Genres => Self::Genres,
            BrowsePage::Genre(_) => Self::Genre,
            BrowsePage::Playlists => Self::Playlists,
            BrowsePage::Playlist(_) => Self::Playlist,
            BrowsePage::SmartPlaylist(_) => Self::SmartMix,
            BrowsePage::Queue => Self::Queue,
            BrowsePage::Search => Self::Search,
            BrowsePage::FolderBrowser => Self::Folders,
            BrowsePage::Folder(_) => Self::Folder,
            BrowsePage::Issue(_) => Self::CheckUp,
            _ => return None,
        })
    }

    /// Whether every entry is a collection rather than a track.
    pub fn lists_collections(self) -> bool {
        matches!(
            self,
            Self::Albums
                | Self::Artists
                | Self::ArtistAlbums
                | Self::Genres
                | Self::Playlists
                | Self::Folders
        )
    }

    pub fn sorts(self) -> &'static [SortKey] {
        match self {
            Self::Albums | Self::ArtistAlbums => &ALBUM_KEYS,
            Self::Artists | Self::Genres | Self::Folders => &GROUP_KEYS,
            Self::Playlists => &PLAYLIST_KEYS,
            // The queue plays in the order it is shown.
            Self::Queue => &[],
            Self::Album | Self::Playlist | Self::SmartMix | Self::Search | Self::CheckUp => {
                &SONG_KEYS
            }
            _ => &SONG_KEYS[1..],
        }
    }

    /// What the two directions of an order are called on this page.
    pub fn directions(self, key: SortKey) -> (&'static str, &'static str) {
        match (self, key) {
            (Self::Playlists, SortKey::Default) => SortKey::Added.directions(),
            _ => key.directions(),
        }
    }

    /// A page's own order has a name people recognise.
    pub fn sort_label(self, key: SortKey) -> &'static str {
        match (self, key) {
            (Self::Album, SortKey::Default) => "Album order",
            (Self::Playlist, SortKey::Default) => "Playlist order",
            (Self::SmartMix, SortKey::Default) => "Mix order",
            (Self::Search, SortKey::Default) => "Best match",
            (Self::CheckUp, SortKey::Default) => "Grouped",
            (Self::Playlists, SortKey::Default) => "Date created",
            (Self::Artists | Self::Genres | Self::Playlists | Self::Folders, SortKey::Title) => {
                "Name"
            }
            _ => key.label(),
        }
    }

    pub fn default_view(self) -> PageView {
        let (layout, sort) = match self {
            Self::Albums | Self::Artists | Self::ArtistAlbums | Self::Genres => {
                (Layout::Grid, SortKey::Title)
            }
            Self::Playlists => (Layout::Grid, SortKey::Default),
            Self::Recent => (Layout::List, SortKey::Added),
            Self::MostPlayed => (Layout::List, SortKey::Plays),
            Self::RecentlyPlayed => (Layout::List, SortKey::LastPlayed),
            Self::Album
            | Self::Playlist
            | Self::SmartMix
            | Self::Search
            | Self::Queue
            | Self::CheckUp => (Layout::List, SortKey::Default),
            _ => (Layout::List, SortKey::Title),
        };
        PageView {
            layout,
            sort,
            descending: sort.starts_descending(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageView {
    pub layout: Layout,
    pub sort: SortKey,
    pub descending: bool,
}

impl PageView {
    /// Order by `key`. Choosing the current key again turns the order around.
    pub fn sort_by(&mut self, key: SortKey) {
        self.descending = if self.sort == key {
            !self.descending
        } else {
            key.starts_descending()
        };
        self.sort = key;
    }
}

/// Views that differ from their defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Views(BTreeMap<ViewKind, PageView>);

impl Views {
    pub fn get(&self, kind: ViewKind) -> PageView {
        self.0
            .get(&kind)
            .copied()
            .unwrap_or_else(|| kind.default_view())
    }

    /// Remember a view, ignoring an order the page does not offer.
    pub fn set(&mut self, kind: ViewKind, mut view: PageView) {
        let default = kind.default_view();
        if !kind.sorts().contains(&view.sort) {
            view.sort = default.sort;
            view.descending = default.descending;
        }
        if view == default {
            self.0.remove(&kind);
        } else {
            self.0.insert(kind, view);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

impl<'de> Deserialize<'de> for Views {
    /// Skip entries this version does not know, so one of them cannot discard every preference.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = BTreeMap::<String, serde_json::Value>::deserialize(deserializer)?;
        let mut views = Self::default();
        for (kind, view) in raw {
            if let (Ok(kind), Ok(view)) = (
                serde_json::from_value(serde_json::Value::String(kind)),
                serde_json::from_value(view),
            ) {
                views.set(kind, view);
            }
        }
        Ok(views)
    }
}

/// Optional columns of a track list, in the order they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Column {
    Artist,
    Album,
    Genre,
    Year,
    Plays,
    LastPlayed,
    Added,
    Size,
    Format,
}

impl Column {
    pub const ALL: [Self; 9] = [
        Self::Artist,
        Self::Album,
        Self::Genre,
        Self::Year,
        Self::Plays,
        Self::LastPlayed,
        Self::Added,
        Self::Size,
        Self::Format,
    ];
    pub const DEFAULT: [Self; 3] = [Self::Artist, Self::Album, Self::Format];

    pub fn label(self) -> &'static str {
        match self {
            Self::Plays => "Plays",
            Self::Added => "Added",
            Self::Size => "Size",
            Self::Format => "Format",
            _ => self.sort_key().label(),
        }
    }

    pub fn sort_key(self) -> SortKey {
        match self {
            Self::Artist => SortKey::Artist,
            Self::Album => SortKey::Album,
            Self::Genre => SortKey::Genre,
            Self::Year => SortKey::Year,
            Self::Plays => SortKey::Plays,
            Self::LastPlayed => SortKey::LastPlayed,
            Self::Added => SortKey::Added,
            Self::Size => SortKey::Size,
            Self::Format => SortKey::Quality,
        }
    }
}

/// Read known columns and ignore the rest, for the same reason as [`Views`].
pub(crate) fn lenient_columns<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Column>, D::Error> {
    let raw = Vec::<serde_json::Value>::deserialize(deserializer)?;
    let mut columns: Vec<Column> = raw
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .collect();
    columns.sort_unstable();
    columns.dedup();
    Ok(columns)
}

/// A comparable value. Entries without one, such as tracks never played, always come last.
enum Value {
    Missing,
    Number(f64),
    Text(String),
}

impl Value {
    fn text(text: &str) -> Self {
        if text.trim().is_empty() {
            Self::Missing
        } else {
            Self::Text(natural_key(text))
        }
    }

    fn number(number: Option<f64>) -> Self {
        number.map_or(Self::Missing, Self::Number)
    }

    fn compare(&self, other: &Self, descending: bool) -> Ordering {
        let order = match (self, other) {
            (Self::Missing, Self::Missing) => return Ordering::Equal,
            (Self::Missing, _) => return Ordering::Greater,
            (_, Self::Missing) => return Ordering::Less,
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            (Self::Number(_), Self::Text(_)) => Ordering::Less,
            (Self::Text(_), Self::Number(_)) => Ordering::Greater,
        };
        if descending { order.reverse() } else { order }
    }
}

fn song_value(song: &Song, key: SortKey) -> Value {
    let details = &song.details;
    match key {
        SortKey::Artist => Value::text(&song.artist),
        SortKey::AlbumArtist => Value::text(&song.album_artist),
        SortKey::Album => Value::text(&song.album),
        SortKey::Genre => Value::text(&song.genre),
        SortKey::Composer => Value::text(&details.composer),
        SortKey::Year => Value::number(song.year.map(f64::from)),
        SortKey::Duration => Value::Number(song.duration),
        SortKey::Added => Value::Number(song.added_at as f64),
        SortKey::LastPlayed => Value::number(song.last_played.map(|time| time as f64)),
        SortKey::Plays => Value::Number(f64::from(song.play_count)),
        SortKey::Favorite => Value::Number(f64::from(u8::from(song.favorite))),
        SortKey::Quality => Value::Number(quality(song)),
        SortKey::Bitrate => Value::number(details.bitrate.map(f64::from)),
        SortKey::Format => Value::text(&details.format),
        SortKey::Size => Value::Number(details.file_size as f64),
        SortKey::Path => Value::Text(natural_key(&song.path.to_string_lossy())),
        _ => Value::text(&song.title),
    }
}

/// Rank sound quality: lossless above lossy, then resolution, then bitrate.
fn quality(song: &Song) -> f64 {
    let details = &song.details;
    let resolution = f64::from(details.sample_rate.unwrap_or(0))
        * f64::from(
            details
                .bit_depth
                .unwrap_or(if details.is_dsd { 1 } else { 0 }),
        );
    let bitrate = f64::from(details.bitrate.unwrap_or(0));
    if song.is_lossless() {
        1e12 + resolution * 1e3 + bitrate
    } else {
        bitrate
    }
}

/// Sort shared songs in place. Text ignores case and orders embedded numbers by value. Tracks
/// that share an artist, album, or similar stay in album order whichever way the list runs.
pub fn sort_songs(songs: &mut [Arc<Song>], key: SortKey, descending: bool) {
    let by_album = matches!(
        key,
        SortKey::Artist
            | SortKey::AlbumArtist
            | SortKey::Album
            | SortKey::Genre
            | SortKey::Composer
            | SortKey::Year
    );
    let mut keyed: Vec<_> = songs
        .iter()
        .map(|song| {
            let album = by_album.then(|| {
                (
                    natural_key(&song.album),
                    song.disc.unwrap_or(1),
                    song.track.unwrap_or(0),
                )
            });
            let value = song_value(song, key);
            (value, album, natural_key(&song.title), Arc::clone(song))
        })
        .collect();
    keyed.sort_unstable_by(|(a, album_a, title_a, x), (b, album_b, title_b, y)| {
        a.compare(b, descending)
            .then_with(|| album_a.cmp(album_b))
            .then_with(|| title_a.cmp(title_b))
            .then(x.id.cmp(&y.id))
    });
    for (slot, (.., song)) in songs.iter_mut().zip(keyed) {
        *slot = song;
    }
}

/// What a collection is compared by, besides its totals.
pub(crate) struct GroupLabel<'a> {
    pub title: &'a str,
    pub artist: &'a str,
}

/// Sort collections in place. `label` returns `None` for rows that are not collections, which
/// keep their place after the others.
pub(crate) fn sort_collections<T>(
    items: &mut [T],
    key: SortKey,
    descending: bool,
    label: impl for<'a> Fn(&'a T) -> Option<(GroupLabel<'a>, &'a GroupStats)>,
) {
    items.sort_by_cached_key(|item| {
        let Some((label, stats)) = label(item) else {
            return Entry {
                value: Value::Missing,
                descending,
                ties: Default::default(),
            };
        };
        let value = match key {
            SortKey::Artist | SortKey::AlbumArtist => Value::text(label.artist),
            SortKey::Genre => Value::text(&stats.genre),
            SortKey::Year => Value::number(stats.year.map(f64::from)),
            SortKey::Duration => Value::Number(stats.duration),
            SortKey::Added => Value::number((stats.added > 0).then_some(stats.added as f64)),
            SortKey::LastPlayed => Value::number(stats.last_played.map(|time| time as f64)),
            SortKey::Plays => Value::Number(stats.plays as f64),
            SortKey::Size => Value::Number(stats.size as f64),
            SortKey::Tracks => Value::Number(stats.tracks as f64),
            SortKey::Albums => Value::Number(stats.albums as f64),
            _ => Value::text(label.title),
        };
        Entry {
            value,
            descending,
            ties: (
                // An artist's records read best in the order they came out.
                if key == SortKey::Artist {
                    stats.year
                } else {
                    None
                },
                natural_key(label.title),
                natural_key(label.artist),
                label.title.to_owned(),
                label.artist.to_owned(),
            ),
        }
    });
}

struct Entry {
    value: Value,
    descending: bool,
    /// Names that differ only by case still need a stable order.
    ties: (Option<u32>, String, String, String, String),
}

impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.value
            .compare(&other.value, self.descending)
            .then_with(|| self.ties.cmp(&other.ties))
    }
}
impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Entry {}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: i64, edit: impl FnOnce(&mut Song)) -> Arc<Song> {
        let mut song = Song {
            id,
            title: format!("Song {id}"),
            artist: "Artist".into(),
            album: "Album".into(),
            ..Default::default()
        };
        edit(&mut song);
        Arc::new(song)
    }

    fn order(songs: &[Arc<Song>], key: SortKey, descending: bool) -> Vec<i64> {
        let mut songs = songs.to_vec();
        sort_songs(&mut songs, key, descending);
        songs.iter().map(|song| song.id).collect()
    }

    #[test]
    fn unknown_values_come_last_in_both_directions() {
        let songs = [
            song(1, |s| s.last_played = None),
            song(2, |s| s.last_played = Some(50)),
            song(3, |s| s.last_played = Some(90)),
        ];
        assert_eq!(order(&songs, SortKey::LastPlayed, true), [3, 2, 1]);
        assert_eq!(order(&songs, SortKey::LastPlayed, false), [2, 3, 1]);
        let songs = [
            song(1, |s| s.genre = " ".into()),
            song(2, |s| s.genre = "Jazz".into()),
            song(3, |s| s.genre = "ambient".into()),
        ];
        assert_eq!(order(&songs, SortKey::Genre, false), [3, 2, 1]);
        assert_eq!(order(&songs, SortKey::Genre, true), [2, 3, 1]);
    }

    #[test]
    fn albums_keep_their_track_order_when_the_list_is_reversed() {
        let track = |id, album: &str, track| {
            let album = album.to_owned();
            song(id, |s| {
                s.album = album;
                s.track = Some(track);
            })
        };
        let songs = [
            track(1, "B", 2),
            track(2, "A", 2),
            track(3, "B", 1),
            track(4, "A", 1),
        ];
        assert_eq!(order(&songs, SortKey::Album, false), [4, 2, 3, 1]);
        assert_eq!(order(&songs, SortKey::Album, true), [3, 1, 4, 2]);
        assert_eq!(order(&songs, SortKey::Artist, true), [4, 2, 3, 1]);
    }

    #[test]
    fn quality_puts_lossless_above_any_lossy_bitrate() {
        let format = |id, format: &str, rate, depth, bitrate| {
            let format = format.to_owned();
            song(id, |s| {
                s.details.format = format;
                s.details.sample_rate = Some(rate);
                s.details.bit_depth = depth;
                s.details.bitrate = Some(bitrate);
            })
        };
        let songs = [
            format(1, "MP3", 48_000, None, 320),
            format(2, "FLAC", 44_100, Some(16), 250),
            format(3, "FLAC", 96_000, Some(24), 2800),
            format(4, "MP3", 44_100, None, 128),
        ];
        assert_eq!(order(&songs, SortKey::Quality, true), [3, 2, 1, 4]);
    }

    #[test]
    fn every_page_offers_its_default_order_and_every_order_sorts() {
        let songs: Vec<_> = (1..=5).map(|id| song(id, |_| {})).collect();
        for kind in ViewKind::ALL {
            let view = kind.default_view();
            if kind == ViewKind::Queue {
                assert!(kind.sorts().is_empty());
            } else {
                assert!(kind.sorts().contains(&view.sort), "{kind:?}");
            }
            for key in kind.sorts() {
                let (up, down) = key.directions();
                assert_ne!(up, down);
                assert_eq!(order(&songs, *key, false).len(), songs.len());
            }
        }
    }

    #[test]
    fn choosing_the_same_order_twice_turns_it_around() {
        let mut view = ViewKind::Songs.default_view();
        view.sort_by(SortKey::Plays);
        assert!(view.sort == SortKey::Plays && view.descending);
        view.sort_by(SortKey::Plays);
        assert!(!view.descending);
        view.sort_by(SortKey::Artist);
        assert!(!view.descending);
    }

    #[test]
    fn unknown_or_unsuitable_saved_views_are_ignored() {
        let views: Views = serde_json::from_str(
            r#"{"Albums":{"layout":"Compact","sort":"Year","descending":true},
                "Artists":{"layout":"Compact","sort":"Bitrate","descending":true},
                "Songs":{"layout":"Hologram","sort":"Title","descending":true},
                "Podcasts":{"layout":"List","sort":"Title","descending":false}}"#,
        )
        .unwrap();
        assert_eq!(views.get(ViewKind::Albums).sort, SortKey::Year);
        let artists = views.get(ViewKind::Artists);
        assert_eq!(artists.layout, Layout::Compact);
        assert_eq!(artists.sort, SortKey::Title);
        assert_eq!(views.get(ViewKind::Songs), ViewKind::Songs.default_view());
        let saved = serde_json::to_string(&views).unwrap();
        assert_eq!(serde_json::from_str::<Views>(&saved).unwrap(), views);
    }
}
