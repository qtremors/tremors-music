// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Find tracks whose tags or files deserve attention. Nothing here changes a file.

use crate::{model::Song, text::natural_key};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    sync::Arc,
};

/// Copies of a recording may differ slightly in length because of encoder padding.
const DURATION_TOLERANCE: f64 = 2.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Issue {
    Duplicates,
    SplitAlbums,
    Untagged,
    NoTrackNumber,
    NoArtwork,
    NoGenre,
    NoYear,
}

impl Issue {
    pub const ALL: [Self; 7] = [
        Self::Duplicates,
        Self::SplitAlbums,
        Self::Untagged,
        Self::NoTrackNumber,
        Self::NoArtwork,
        Self::NoGenre,
        Self::NoYear,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Duplicates => "Duplicate tracks",
            Self::SplitAlbums => "Split albums",
            Self::Untagged => "Missing artist or album",
            Self::NoTrackNumber => "Missing track numbers",
            Self::NoArtwork => "Missing artwork",
            Self::NoGenre => "Missing genre",
            Self::NoYear => "Missing year",
        }
    }

    pub fn advice(self) -> &'static str {
        match self {
            Self::Duplicates => {
                "Same title and artist with the same length. The best quality copy is listed first."
            }
            Self::SplitAlbums => {
                "One folder and album title, but different album artists. Select them and set one album artist."
            }
            Self::Untagged => "Select tracks from one album and fill in the shared tags.",
            Self::NoTrackNumber => "These albums cannot play in order until tracks are numbered.",
            Self::NoArtwork => {
                "Add a picture in Edit metadata, or place cover.jpg beside the music and scan."
            }
            Self::NoGenre => "Genres improve song radio and the Genres page.",
            Self::NoYear => "Years let albums sort by release and help smart mixes.",
        }
    }

    /// Affected tracks, with tracks that belong together listed together.
    pub fn find(self, songs: &[Arc<Song>]) -> Vec<Arc<Song>> {
        let simple = |test: fn(&Song) -> bool| {
            let mut found: Vec<_> = songs.iter().filter(|song| test(song)).cloned().collect();
            sort_by_album(&mut found);
            found
        };
        match self {
            Self::Duplicates => duplicates(songs).into_iter().flatten().collect(),
            Self::SplitAlbums => split_albums(songs),
            Self::Untagged => simple(is_untagged),
            Self::NoTrackNumber => unnumbered(songs),
            Self::NoArtwork => simple(|song| song.cover.is_none()),
            Self::NoGenre => simple(|song| song.genre.trim().is_empty()),
            Self::NoYear => simple(|song| song.year.is_none()),
        }
    }
}

fn is_unknown(value: &str, unknown: &str) -> bool {
    value.trim().is_empty() || value == unknown
}

fn is_untagged(song: &Song) -> bool {
    is_unknown(&song.artist, "Unknown Artist") || is_unknown(&song.album, "Unknown Album")
}

fn sort_by_album(songs: &mut [Arc<Song>]) {
    songs.sort_by_cached_key(|song| {
        (
            natural_key(&song.album_artist),
            natural_key(&song.album),
            song.disc.unwrap_or(1),
            song.track.unwrap_or(0),
            natural_key(&song.title),
            song.id,
        )
    });
}

/// Higher is better: lossless before lossy, then resolution, then bitrate.
fn quality(song: &Song) -> impl Ord + use<> {
    let details = &song.details;
    (
        song.is_lossless(),
        song.is_hires(),
        details.bit_depth.unwrap_or(0),
        details.sample_rate.unwrap_or(0),
        details.bitrate.unwrap_or(0),
        // Between equal files, the one with more of a history is the one to keep.
        song.play_count,
        song.favorite,
    )
}

/// Groups of copies of one recording, best quality first.
pub fn duplicates(songs: &[Arc<Song>]) -> Vec<Vec<Arc<Song>>> {
    let mut candidates: BTreeMap<(String, String), Vec<&Arc<Song>>> = BTreeMap::new();
    for song in songs {
        if !is_unknown(&song.artist, "Unknown Artist") {
            candidates
                .entry((natural_key(&song.artist), natural_key(song.title.trim())))
                .or_default()
                .push(song);
        }
    }
    let mut groups = Vec::new();
    for mut same_name in candidates.into_values().filter(|group| group.len() > 1) {
        same_name.sort_by(|a, b| a.duration.total_cmp(&b.duration).then(a.id.cmp(&b.id)));
        // Live versions and remasters often share a title, so lengths must agree too.
        for group in same_name.chunk_by(|a, b| b.duration - a.duration <= DURATION_TOLERANCE) {
            if group.len() > 1 {
                let mut group: Vec<_> = group.iter().map(|song| Arc::clone(song)).collect();
                group.sort_by_key(|song| (Reverse(quality(song)), song.id));
                groups.push(group);
            }
        }
    }
    groups
}

/// Every copy except the best of each group.
pub fn redundant_copies(songs: &[Arc<Song>]) -> HashSet<i64> {
    duplicates(songs)
        .iter()
        .flat_map(|group| group.iter().skip(1).map(|song| song.id))
        .collect()
}

fn split_albums(songs: &[Arc<Song>]) -> Vec<Arc<Song>> {
    let mut albums: BTreeMap<(&Path, String), Vec<&Arc<Song>>> = BTreeMap::new();
    for song in songs {
        if !is_unknown(&song.album, "Unknown Album")
            && let Some(folder) = song.path.parent()
        {
            albums
                .entry((folder, natural_key(&song.album)))
                .or_default()
                .push(song);
        }
    }
    albums
        .into_values()
        .filter(|album| {
            album
                .iter()
                .any(|song| song.album_artist != album[0].album_artist)
        })
        .flat_map(|album| {
            let mut album: Vec<_> = album.into_iter().map(Arc::clone).collect();
            album.sort_by_key(|song| (song.disc.unwrap_or(1), song.track.unwrap_or(0), song.id));
            album
        })
        .collect()
}

/// Unnumbered tracks on albums with more than one track. Singles do not need a number.
fn unnumbered(songs: &[Arc<Song>]) -> Vec<Arc<Song>> {
    let mut sizes: HashMap<(&str, &str), usize> = HashMap::new();
    for song in songs {
        *sizes.entry((&song.album, &song.album_artist)).or_default() += 1;
    }
    let mut found: Vec<_> = songs
        .iter()
        .filter(|song| {
            song.track.is_none()
                && !is_unknown(&song.album, "Unknown Album")
                && sizes[&(song.album.as_str(), song.album_artist.as_str())] > 1
        })
        .cloned()
        .collect();
    sort_by_album(&mut found);
    found
}

/// One line of the check-up page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub issue: Issue,
    pub tracks: usize,
}

/// Count every issue. Issues without tracks are included so progress is visible.
pub fn summary(songs: &[Arc<Song>]) -> Vec<Finding> {
    Issue::ALL
        .into_iter()
        .map(|issue| Finding {
            issue,
            tracks: issue.find(songs).len(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TrackDetails;

    fn song(id: i64, title: &str, artist: &str, duration: f64) -> Song {
        Song {
            id,
            title: title.into(),
            artist: artist.into(),
            album: "Album".into(),
            album_artist: artist.into(),
            genre: "Rock".into(),
            year: Some(2000),
            track: Some(id as u32),
            cover: Some("cover.png".into()),
            path: format!("/music/{artist}/{id}.flac").into(),
            duration,
            ..Default::default()
        }
    }

    fn ids(songs: &[Arc<Song>]) -> Vec<i64> {
        songs.iter().map(|song| song.id).collect()
    }

    fn with_format(song: Song, format: &str, bitrate: u32) -> Song {
        Song {
            details: TrackDetails {
                format: format.into(),
                bitrate: Some(bitrate),
                ..Default::default()
            },
            ..song
        }
    }

    #[test]
    fn duplicates_need_matching_names_and_lengths_and_put_the_best_copy_first() {
        let songs: Vec<Arc<Song>> = [
            with_format(song(1, "Hello", "Ann", 200.), "MP3", 320),
            with_format(song(2, "hello", "ann", 200.8), "FLAC", 900),
            with_format(song(3, "Hello", "Ann", 201.5), "MP3", 128),
            // A longer live version is a different recording.
            with_format(song(4, "Hello", "Ann", 290.), "FLAC", 900),
            with_format(song(5, "Hello", "Bob", 200.), "FLAC", 900),
            with_format(song(6, "Hello", "Unknown Artist", 200.), "FLAC", 900),
            with_format(song(7, "Hello", "Unknown Artist", 200.), "FLAC", 900),
        ]
        .map(Arc::new)
        .into();
        assert_eq!(ids(&Issue::Duplicates.find(&songs)), [2, 1, 3]);
        assert_eq!(redundant_copies(&songs), HashSet::from([1, 3]));
    }

    #[test]
    fn split_albums_share_a_folder_and_title() {
        let mut songs = vec![
            song(1, "One", "Ann", 100.),
            song(2, "Two", "Ann feat. Bob", 100.),
            song(3, "Three", "Cat", 100.),
        ];
        for song in &mut songs[..2] {
            song.path = format!("/music/shared/{}.flac", song.id).into();
        }
        let songs: Vec<_> = songs.into_iter().map(Arc::new).collect();
        assert_eq!(ids(&Issue::SplitAlbums.find(&songs)), [1, 2]);
    }

    #[test]
    fn missing_tags_are_found_without_flagging_singles() {
        let complete = song(1, "Fine", "Ann", 100.);
        let bare = Song {
            artist: "Unknown Artist".into(),
            genre: " ".into(),
            year: None,
            track: None,
            cover: None,
            ..song(2, "Bare", "Ann", 100.)
        };
        let single = Song {
            album: "Single".into(),
            track: None,
            ..song(3, "Single", "Ann", 100.)
        };
        let songs: Vec<_> = [complete, bare, single].map(Arc::new).into();
        for (issue, expected) in [
            (Issue::Duplicates, vec![]),
            (Issue::Untagged, vec![2]),
            (Issue::NoTrackNumber, vec![2]),
            (Issue::NoArtwork, vec![2]),
            (Issue::NoGenre, vec![2]),
            (Issue::NoYear, vec![2]),
        ] {
            assert_eq!(ids(&issue.find(&songs)), expected, "{issue:?}");
        }
        let summary = summary(&songs);
        assert_eq!(summary.len(), Issue::ALL.len());
        assert_eq!(summary.iter().map(|f| f.tracks).sum::<usize>(), 5);
    }
}
