// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Offline Smart Playlists and structured audiophile query evaluation.

use crate::model::Song;
use serde::{Deserialize, Serialize};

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

pub fn all_smart_playlists(custom: &[SmartPlaylist]) -> Vec<SmartPlaylist> {
    let mut all = builtin_smart_playlists();
    all.extend(custom.iter().cloned());
    all
}

/// Evaluate an audiophile query string against a single song.
///
/// Supported tokens (space-separated AND):
/// - `lossless:true|false`, `hires:true|false`, `dsd:true|false`, `cue:true|false`
/// - `favorite:true|false`, `unplayed:true|false`, `rg:present|missing`
/// - `format:flac`, `codec:opus`, `artist:...`, `album:...`, `genre:...`, `composer:...`
/// - `rate>=96000`, `rate>48000`, `rate<=44100`, `bits>=24`, `year>=2020`, `played>=3`
/// - Bare text words match title, artist, album, genre, composer, or format.
pub fn matches_query(song: &Song, query: &str) -> bool {
    Query::parse(query).matches(song)
}

/// A query parsed once and evaluated against many songs.
#[derive(Clone, Debug, Default)]
pub struct Query(Vec<Token>);

#[derive(Clone, Debug)]
enum Token {
    Number {
        field: NumberField,
        op: &'static str,
        value: u32,
    },
    Flag(Flag, bool),
    Text(TextField, String),
    Words(crate::text::Words),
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
}

#[derive(Clone, Copy, Debug)]
enum TextField {
    Format,
    Artist,
    Album,
    Genre,
    Composer,
    Title,
}

impl Query {
    pub fn parse(query: &str) -> Self {
        Self(
            split_tokens(query)
                .iter()
                .map(|t| Token::parse(t))
                .collect(),
        )
    }

    pub fn matches(&self, song: &Song) -> bool {
        self.0.iter().all(|token| token.matches(song))
    }
}

fn split_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in input.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch.is_whitespace() && !in_quotes {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn cmp_num(actual: u32, op: &str, target: u32) -> bool {
    match op {
        ">=" => actual >= target,
        "<=" => actual <= target,
        ">" => actual > target,
        "<" => actual < target,
        "=" | "==" => actual == target,
        _ => false,
    }
}

fn parse_numeric_filter(token: &str) -> Option<(&str, &'static str, u32)> {
    for op in [">=", "<=", "==", ">", "<", "="] {
        if let Some((field, val)) = token.split_once(op)
            && let Ok(num) = val.trim().parse::<u32>()
        {
            return Some((field.trim(), op, num));
        }
    }
    None
}

impl Token {
    fn parse(token: &str) -> Self {
        let lower = token.to_lowercase();
        let words = || Self::Words(crate::text::Words::new(token));
        if let Some((field, op, value)) = parse_numeric_filter(&lower) {
            let field = match field {
                "rate" | "sr" | "hz" => NumberField::Rate,
                "bits" | "depth" | "bitdepth" => NumberField::Bits,
                "bitrate" | "kbps" => NumberField::Bitrate,
                "year" => NumberField::Year,
                "played" | "plays" => NumberField::Plays,
                "duration" | "secs" => NumberField::Duration,
                _ => return words(),
            };
            return Self::Number { field, op, value };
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
            "format" | "codec" => text(TextField::Format),
            "artist" => text(TextField::Artist),
            "album" => text(TextField::Album),
            "genre" => text(TextField::Genre),
            "composer" => text(TextField::Composer),
            "title" => text(TextField::Title),
            _ => words(),
        }
    }

    fn matches(&self, song: &Song) -> bool {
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
            .is_some_and(|actual| cmp_num(actual, op, *value)),
            Self::Flag(flag, on) => {
                *on == match flag {
                    Flag::Lossless => song.is_lossless(),
                    Flag::HiRes => song.is_hires(),
                    Flag::Dsd => details.is_dsd,
                    Flag::Cue => song.is_cue_track(),
                    Flag::Favorite => song.favorite,
                    Flag::Unplayed => song.play_count == 0,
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
}
