// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Offline Smart Playlists and structured audiophile query evaluation.

use crate::{model::Song, text::natural_key};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, sync::Arc};

const DAY: i64 = 24 * 60 * 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartPlaylist {
    pub id: String,
    pub name: String,
    pub query: String,
    pub builtin: bool,
}

/// Curated offline audiophile smart mixes available out of the box.
pub fn builtin_smart_playlists() -> Vec<SmartPlaylist> {
    vec![
        SmartPlaylist {
            id: "builtin:daily".into(),
            name: "Daily Mix".into(),
            query: "duration>=60 duration<15m sort:random limit:50".into(),
            builtin: true,
        },
        SmartPlaylist {
            id: "builtin:forgotten".into(),
            name: "Forgotten Favorites".into(),
            query: "favorite:true OR plays>=5 lastplayed>60d sort:lastplayed".into(),
            builtin: true,
        },
        SmartPlaylist {
            id: "builtin:hires".into(),
            name: "Hi-Res Audio".into(),
            query: "hires:true".into(),
            builtin: true,
        },
        SmartPlaylist {
            id: "builtin:lossless".into(),
            name: "Lossless Archive".into(),
            query: "lossless:true".into(),
            builtin: true,
        },
        SmartPlaylist {
            id: "builtin:unplayed".into(),
            name: "Unplayed".into(),
            query: "unplayed:true".into(),
            builtin: true,
        },
        SmartPlaylist {
            id: "builtin:missing-rg".into(),
            name: "Needs ReplayGain".into(),
            query: "rg:missing".into(),
            builtin: true,
        },
    ]
}

/// What a built-in mix holds, in plain words. Mixes made by hand are described by their query.
pub fn builtin_description(id: &str) -> Option<&'static str> {
    Some(match id {
        "builtin:daily" => "50 tracks chosen at random",
        "builtin:forgotten" => "Liked or often played, but not for two months",
        "builtin:hires" => "More than CD quality",
        "builtin:lossless" => "Nothing lost to compression",
        "builtin:unplayed" => "Not played yet",
        "builtin:missing-rg" => "Not measured for even loudness yet",
        _ => return None,
    })
}

pub fn all_smart_playlists(custom: &[SmartPlaylist]) -> Vec<SmartPlaylist> {
    let mut all = builtin_smart_playlists();
    all.extend(custom.iter().cloned());
    all
}

/// Evaluate an audiophile query string against a single song.
///
/// Terms are separated by spaces and must all match:
/// - `lossless:true|false`, `hires:true|false`, `dsd:true|false`, `cue:true|false`
/// - `favorite:true|false`, `unplayed:true|false`, `rg:present|missing`, `cover:missing`
/// - `format:flac`, `codec:opus`, `artist:...`, `album:...`, `genre:...`, `composer:...`,
///   `title:...`, `folder:...`
/// - `rate>=96000`, `bits>=24`, `bitrate<192`, `year>=2020`, `plays>=3`, `duration>10m`
/// - `added<30d` is less than 30 days ago and `lastplayed>6m` more than six months ago, or never.
///   Units are `d`, `w`, `m`, and `y`.
/// - Bare text words match title, artist, album, genre, composer, or format.
///
/// `OR` between two terms accepts either, and binds tighter than a space, so
/// `genre:jazz OR genre:blues year<1970` finds old jazz and old blues. A leading `-` excludes, as in
/// `-genre:live`. Quotes keep spaces, and make `-` and `OR` ordinary text.
///
/// `sort:` with `title`, `artist`, `album`, `year`, `added`, `lastplayed`, `plays`, `duration`, or
/// `random` orders the result, and `sort:-plays` reverses it. `limit:50` keeps the first 50 tracks.
pub fn matches_query(song: &Song, query: &str) -> bool {
    Query::parse(query).matches(song)
}

/// A query parsed once and evaluated against many songs.
#[derive(Clone, Debug, Default)]
pub struct Query {
    /// Every group must match; a group matches when any of its terms does.
    groups: Vec<Vec<Term>>,
    order: Option<(Order, bool)>,
    limit: Option<usize>,
    now: i64,
}

#[derive(Clone, Debug)]
struct Term {
    token: Token,
    excluded: bool,
}

#[derive(Clone, Debug)]
enum Token {
    Number {
        field: NumberField,
        op: &'static str,
        value: u32,
    },
    /// Time since an event, compared in seconds.
    Age {
        field: AgeField,
        op: &'static str,
        seconds: i64,
    },
    Flag(Flag, bool),
    Text(TextField, String),
    Words(crate::text::Words),
}

#[derive(Clone, Copy, Debug)]
enum AgeField {
    Added,
    LastPlayed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    Title,
    Artist,
    Album,
    Year,
    Added,
    LastPlayed,
    Plays,
    Duration,
    Random,
}

#[derive(Clone, Copy, Debug)]
enum NumberField {
    Rate,
    Bits,
    Bitrate,
    Year,
    Plays,
    Duration,
}

#[derive(Clone, Copy, Debug)]
enum Flag {
    Lossless,
    HiRes,
    Dsd,
    Cue,
    Favorite,
    Unplayed,
    ReplayGain,
    Cover,
}

#[derive(Clone, Copy, Debug)]
enum TextField {
    Format,
    Artist,
    Album,
    Genre,
    Composer,
    Title,
    Folder,
}

impl Query {
    pub fn parse(query: &str) -> Self {
        Self::parse_at(query, crate::model::now())
    }

    /// Parse with a fixed current time, which ages and the daily random order depend on.
    pub fn parse_at(query: &str, now: i64) -> Self {
        let mut parsed = Self {
            now,
            ..Self::default()
        };
        let mut joined = false;
        for raw in split_tokens(query) {
            if !raw.quoted {
                if raw.text == "OR" {
                    joined = !parsed.groups.is_empty();
                    continue;
                }
                if parsed.parse_directive(&raw.text) {
                    continue;
                }
            }
            let excluded = !raw.quoted && raw.text.len() > 1 && raw.text.starts_with('-');
            let term = Term {
                token: if raw.quoted {
                    Token::Words(crate::text::Words::new(&raw.text))
                } else {
                    Token::parse(&raw.text[usize::from(excluded)..])
                },
                excluded,
            };
            match parsed.groups.last_mut() {
                Some(group) if joined => group.push(term),
                _ => parsed.groups.push(vec![term]),
            }
            joined = false;
        }
        parsed
    }

    /// Read `sort:` and `limit:`, which shape the result instead of filtering it.
    fn parse_directive(&mut self, token: &str) -> bool {
        let lower = token.to_lowercase();
        if let Some(limit) = lower.strip_prefix("limit:") {
            let Ok(limit) = limit.parse() else {
                return false;
            };
            self.limit = Some(limit);
            return true;
        }
        let Some(order) = lower.strip_prefix("sort:") else {
            return false;
        };
        let (order, reversed) = match order.strip_prefix('-') {
            Some(order) => (order, true),
            None => (order, false),
        };
        let order = match order {
            "title" => Order::Title,
            "artist" => Order::Artist,
            "album" => Order::Album,
            "year" => Order::Year,
            "added" => Order::Added,
            "lastplayed" => Order::LastPlayed,
            "plays" => Order::Plays,
            "duration" => Order::Duration,
            "random" => Order::Random,
            _ => return false,
        };
        self.order = Some((order, reversed));
        true
    }

    pub fn matches(&self, song: &Song) -> bool {
        self.groups.iter().all(|group| {
            group
                .iter()
                .any(|term| term.token.matches(song, self.now) != term.excluded)
        })
    }

    /// Whether every term is a rule, with no plain search words.
    pub fn is_structured(&self) -> bool {
        self.groups
            .iter()
            .flatten()
            .all(|term| !matches!(term.token, Token::Words(_)))
    }

    /// Number of tracks `select` would return.
    pub fn count(&self, songs: &[Arc<Song>]) -> usize {
        let matching = songs.iter().filter(|song| self.matches(song)).count();
        self.limit.map_or(matching, |limit| matching.min(limit))
    }

    /// Whether the query chooses its own order, which replaces the one picked for the page.
    pub fn is_ordered(&self) -> bool {
        self.order.is_some()
    }

    /// Matching songs in the query's order, up to its limit.
    pub fn select(&self, songs: &[Arc<Song>]) -> Vec<Arc<Song>> {
        let mut selected: Vec<_> = songs.iter().filter(|s| self.matches(s)).cloned().collect();
        if let Some((order, reversed)) = self.order {
            order.sort(&mut selected, self.now);
            if reversed {
                selected.reverse();
            }
        }
        if let Some(limit) = self.limit {
            selected.truncate(limit);
        }
        selected
    }
}

impl Order {
    /// Newest, longest, and most played come first; names run from A to Z.
    fn sort(self, songs: &mut [Arc<Song>], now: i64) {
        match self {
            Self::Title => songs.sort_by_cached_key(|s| natural_key(&s.title)),
            Self::Artist => songs.sort_by_cached_key(|s| {
                (
                    natural_key(&s.artist),
                    natural_key(&s.album),
                    s.disc,
                    s.track,
                )
            }),
            Self::Album => songs.sort_by_cached_key(|s| {
                (
                    natural_key(&s.album),
                    natural_key(&s.album_artist),
                    s.disc,
                    s.track,
                )
            }),
            Self::Year => songs.sort_by_key(|s| Reverse(s.year)),
            Self::Added => songs.sort_by_key(|s| Reverse((s.added_at, s.id))),
            Self::LastPlayed => songs.sort_by_key(|s| Reverse(s.last_played)),
            Self::Plays => songs.sort_by_key(|s| Reverse(s.play_count)),
            Self::Duration => songs.sort_by(|a, b| b.duration.total_cmp(&a.duration)),
            // Pages rebuild often, so the order holds for a day instead of changing under the
            // listener.
            Self::Random => songs.sort_by_cached_key(|s| scramble(s.id, now.div_euclid(DAY))),
        }
    }
}

/// Mix a song and a day into an evenly spread number (the SplitMix64 finalizer).
fn scramble(id: i64, day: i64) -> u64 {
    let mut value = (id as u64)
        .wrapping_add((day as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15))
        .wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

#[derive(Default)]
struct RawToken {
    text: String,
    /// Starts with a quote, so it is plain text rather than an operator.
    quoted: bool,
}

fn split_tokens(input: &str) -> Vec<RawToken> {
    let mut tokens = Vec::new();
    let mut current = RawToken::default();
    let mut in_quotes = false;
    for ch in input.chars() {
        if ch == '"' {
            if current.text.is_empty() {
                current.quoted = !in_quotes;
            }
            in_quotes = !in_quotes;
        } else if ch.is_whitespace() && !in_quotes {
            let token = std::mem::take(&mut current);
            if !token.text.is_empty() {
                tokens.push(token);
            }
        } else {
            current.text.push(ch);
        }
    }
    if !current.text.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn compare<T: PartialOrd>(actual: T, op: &str, target: T) -> bool {
    match op {
        ">=" => actual >= target,
        "<=" => actual <= target,
        ">" => actual > target,
        "<" => actual < target,
        "=" | "==" => actual == target,
        _ => false,
    }
}

fn split_comparison(token: &str) -> Option<(&str, &'static str, &str)> {
    [">=", "<=", "==", ">", "<", "="]
        .into_iter()
        .find_map(|op| {
            let (field, value) = token.split_once(op)?;
            Some((field.trim(), op, value.trim()))
        })
}

/// Seconds in an age such as `30d`, `2w`, `6m`, or `1y`. A bare number is days.
fn parse_age(value: &str) -> Option<i64> {
    let digits = value.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let days = match &value[digits.len()..] {
        "" | "d" => 1,
        "w" => 7,
        "m" => 30,
        "y" => 365,
        _ => return None,
    };
    Some(i64::from(digits.parse::<u32>().ok()?) * days * DAY)
}

/// Seconds in a length such as `90`, `90s`, `10m`, `1h`, or `3:30`.
fn parse_length(value: &str) -> Option<u32> {
    if let Some((minutes, seconds)) = value.split_once(':') {
        let minutes: u32 = minutes.parse().ok()?;
        return minutes.checked_mul(60)?.checked_add(seconds.parse().ok()?);
    }
    let digits = value.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let unit = match &value[digits.len()..] {
        "" | "s" => 1,
        "m" => 60,
        "h" => 3_600,
        _ => return None,
    };
    digits.parse::<u32>().ok()?.checked_mul(unit)
}

impl Token {
    fn parse(token: &str) -> Self {
        let lower = token.to_lowercase();
        let words = || Self::Words(crate::text::Words::new(token));
        if let Some((field, op, value)) = split_comparison(&lower) {
            let age = |field| parse_age(value).map(|seconds| Self::Age { field, op, seconds });
            let number = |field| {
                let value = match field {
                    NumberField::Duration => parse_length(value),
                    _ => value.parse().ok(),
                };
                value.map(|value| Self::Number { field, op, value })
            };
            return match field {
                "rate" | "sr" | "hz" => number(NumberField::Rate),
                "bits" | "depth" | "bitdepth" => number(NumberField::Bits),
                "bitrate" | "kbps" => number(NumberField::Bitrate),
                "year" => number(NumberField::Year),
                "played" | "plays" => number(NumberField::Plays),
                "duration" | "secs" => number(NumberField::Duration),
                "added" => age(AgeField::Added),
                "lastplayed" => age(AgeField::LastPlayed),
                _ => None,
            }
            .unwrap_or_else(words);
        }
        let Some((field, value)) = lower.split_once(':') else {
            return words();
        };
        let value = value.trim();
        let on = value != "false" && value != "0";
        let text = |field| Self::Text(field, value.to_owned());
        match field.trim() {
            "lossless" => Self::Flag(Flag::Lossless, on),
            "hires" | "hi-res" => Self::Flag(Flag::HiRes, on),
            "dsd" => Self::Flag(Flag::Dsd, on),
            "cue" => Self::Flag(Flag::Cue, on),
            "favorite" | "fav" => Self::Flag(Flag::Favorite, on),
            "unplayed" => Self::Flag(Flag::Unplayed, on),
            "rg" | "replaygain" => Self::Flag(
                Flag::ReplayGain,
                !matches!(value, "missing" | "none" | "false"),
            ),
            "cover" | "artwork" => {
                Self::Flag(Flag::Cover, !matches!(value, "missing" | "none" | "false"))
            }
            "folder" | "path" => text(TextField::Folder),
            "format" | "codec" => text(TextField::Format),
            "artist" => text(TextField::Artist),
            "album" => text(TextField::Album),
            "genre" => text(TextField::Genre),
            "composer" => text(TextField::Composer),
            "title" => text(TextField::Title),
            _ => words(),
        }
    }

    fn matches(&self, song: &Song, now: i64) -> bool {
        let details = &song.details;
        match self {
            Self::Number { field, op, value } => match field {
                NumberField::Rate => details.sample_rate,
                NumberField::Bits => details.bit_depth.map(u32::from),
                NumberField::Bitrate => details.bitrate,
                NumberField::Year => song.year,
                NumberField::Plays => Some(song.play_count),
                NumberField::Duration => Some(song.duration.max(0.) as u32),
            }
            .is_some_and(|actual| compare(actual, op, *value)),
            Self::Age { field, op, seconds } => {
                let since = match field {
                    AgeField::Added => Some(song.added_at),
                    AgeField::LastPlayed => song.last_played,
                };
                // A track that was never played is longer ago than any age.
                let age = since.map_or(i64::MAX, |since| now.saturating_sub(since).max(0));
                compare(age, op, *seconds)
            }
            Self::Flag(flag, on) => {
                *on == match flag {
                    Flag::Lossless => song.is_lossless(),
                    Flag::HiRes => song.is_hires(),
                    Flag::Dsd => details.is_dsd,
                    Flag::Cue => song.is_cue_track(),
                    Flag::Favorite => song.favorite,
                    Flag::Unplayed => song.play_count == 0,
                    Flag::Cover => song.cover.is_some(),
                    Flag::ReplayGain => {
                        details.tags.contains_key("ReplayGain track")
                            || details.tags.contains_key("ReplayGain album")
                    }
                }
            }
            Self::Text(field, value) => {
                let has = |text: &str| crate::text::contains_lowercase(text, value);
                match field {
                    TextField::Format => has(&details.format),
                    TextField::Artist => has(&song.artist) || has(&song.album_artist),
                    TextField::Album => has(&song.album),
                    TextField::Genre => has(&song.genre),
                    TextField::Composer => {
                        has(&details.composer)
                            || details.tags.get("Composer").is_some_and(|c| has(c))
                    }
                    TextField::Title => has(&song.title),
                    TextField::Folder => song
                        .path
                        .parent()
                        .is_some_and(|folder| has(&folder.to_string_lossy())),
                }
            }
            Self::Words(words) => song.matches_words(words),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TrackDetails;

    #[test]
    fn every_built_in_mix_is_described() {
        for mix in builtin_smart_playlists() {
            assert!(builtin_description(&mix.id).is_some(), "{}", mix.name);
        }
        assert_eq!(builtin_description("custom:1"), None);
    }

    #[test]
    fn evaluates_audiophile_smart_queries() {
        let mut flac = Song {
            title: "Kind of Blue".into(),
            artist: "Miles Davis; John Coltrane".into(),
            year: Some(1959),
            favorite: true,
            details: TrackDetails {
                format: "FLAC".into(),
                sample_rate: Some(96_000),
                bit_depth: Some(24),
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(matches_query(
            &flac,
            "hires:true format:flac rate>=96000 bits>=24"
        ));
        assert!(matches_query(
            &flac,
            "lossless:true rg:missing favorite:true"
        ));
        assert!(!matches_query(&flac, "rg:present"));
        flac.details
            .tags
            .insert("ReplayGain track".into(), "-6.50 dB".into());
        assert!(matches_query(
            &flac,
            "rg:present artist:\"Miles Davis\" year<=1960"
        ));
    }

    const NOW: i64 = 1_000 * DAY;

    fn library() -> Vec<Arc<Song>> {
        [
            (1, "Blue Train", "Jazz", 1957, 9, Some(NOW - 90 * DAY), 640.),
            (2, "Hoochie Man", "Blues", 1954, 2, Some(NOW - DAY), 170.),
            (3, "Blue Monday", "Electronic", 1983, 0, None, 450.),
            (
                4,
                "Live Cut",
                "Jazz; Live",
                1964,
                5,
                Some(NOW - 10 * DAY),
                900.,
            ),
        ]
        .into_iter()
        .map(|(id, title, genre, year, plays, played, duration)| {
            Arc::new(Song {
                id,
                title: title.into(),
                genre: genre.into(),
                year: Some(year),
                play_count: plays,
                last_played: played,
                duration,
                added_at: NOW - id * 10 * DAY,
                path: format!("/music/{genre}/{id}.flac").into(),
                ..Default::default()
            })
        })
        .collect()
    }

    fn select(query: &str) -> Vec<i64> {
        Query::parse_at(query, NOW)
            .select(&library())
            .iter()
            .map(|song| song.id)
            .collect()
    }

    #[test]
    fn alternatives_bind_tighter_than_spaces_and_terms_can_be_excluded() {
        assert_eq!(select("genre:jazz OR genre:blues"), [1, 2, 4]);
        assert_eq!(select("genre:jazz OR genre:blues year<1960"), [1, 2]);
        assert_eq!(select("genre:jazz -genre:live"), [1]);
        assert_eq!(select("blue -monday"), [1, 2]);
        assert_eq!(select("genre:blues OR -plays>0"), [2, 3]);
        // Operators with nothing to act on, and quoted operators, do no harm.
        assert_eq!(select("OR blue OR"), [1, 2, 3]);
        assert_eq!(select("\"OR\""), Vec::<i64>::new());
        assert_eq!(select("\"-monday\""), Vec::<i64>::new());
        assert_eq!(select(""), [1, 2, 3, 4]);
    }

    #[test]
    fn ages_and_lengths_accept_units() {
        assert_eq!(select("added<21d"), [1, 2]);
        assert_eq!(select("added>=1m"), [3, 4]);
        assert_eq!(select("lastplayed<2w"), [2, 4]);
        assert_eq!(select("lastplayed>60d"), [1, 3]);
        assert_eq!(select("duration>10m"), [1, 4]);
        assert_eq!(select("duration<=2:50"), [2]);
        assert_eq!(select("cover:missing folder:electronic"), [3]);
        // Unreadable values are searched for as text instead of matching everything.
        assert_eq!(select("added<soon"), Vec::<i64>::new());
        assert_eq!(select("duration>99999999h"), Vec::<i64>::new());
    }

    #[test]
    fn results_can_be_ordered_and_limited() {
        assert_eq!(select("sort:plays limit:2"), [1, 4]);
        assert_eq!(select("sort:-plays"), [3, 2, 4, 1]);
        assert_eq!(select("sort:title"), [3, 1, 2, 4]);
        assert_eq!(select("sort:added"), [1, 2, 3, 4]);
        assert_eq!(select("sort:lastplayed -unplayed:true"), [2, 4, 1]);
        assert_eq!(select("limit:0"), Vec::<i64>::new());
        assert!(Query::parse("sort:year").is_ordered());
        assert!(!Query::parse("limit:5").is_ordered());
        // Misspelled directives stay visible as an empty result.
        assert_eq!(select("sort:loudness"), Vec::<i64>::new());
    }

    #[test]
    fn random_order_holds_for_a_day_and_built_in_mixes_parse() {
        let songs: Vec<_> = (0..200)
            .map(|id| {
                Arc::new(Song {
                    id,
                    duration: 200.,
                    ..Default::default()
                })
            })
            .collect();
        let order = |now| -> Vec<i64> {
            let query = Query::parse_at("sort:random limit:50", now);
            query.select(&songs).iter().map(|song| song.id).collect()
        };
        assert_eq!(order(NOW), order(NOW + DAY - 1));
        assert_ne!(order(NOW), order(NOW + DAY));
        assert_eq!(order(NOW).len(), 50);
        for mix in builtin_smart_playlists() {
            assert!(!Query::parse(&mix.query).groups.is_empty(), "{}", mix.name);
        }
        assert_eq!(
            select("favorite:true OR plays>=5 lastplayed>60d sort:lastplayed"),
            [1]
        );
    }
}
