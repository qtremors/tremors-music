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
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return true;
    }
    for token in split_tokens(trimmed) {
        if !matches_token(song, &token) {
            return false;
        }
    }
    true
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
        "=" | "==" | ":" => actual == target,
        _ => false,
    }
}

fn parse_numeric_filter(token: &str) -> Option<(&str, &str, u32)> {
    for op in [">=", "<=", "==", ">", "<", "="] {
        if let Some((field, val)) = token.split_once(op)
            && let Ok(num) = val.trim().parse::<u32>()
        {
            return Some((field.trim(), op, num));
        }
    }
    None
}

fn matches_token(song: &Song, token: &str) -> bool {
    let lower = token.to_lowercase();
    if let Some((field, op, num)) = parse_numeric_filter(&lower) {
        return match field {
            "rate" | "sr" | "hz" => song
                .details
                .sample_rate
                .is_some_and(|r| cmp_num(r, op, num)),
            "bits" | "depth" | "bitdepth" => song
                .details
                .bit_depth
                .is_some_and(|b| cmp_num(u32::from(b), op, num)),
            "bitrate" | "kbps" => song.details.bitrate.is_some_and(|b| cmp_num(b, op, num)),
            "year" => song.year.is_some_and(|y| cmp_num(y, op, num)),
            "played" | "plays" => cmp_num(song.play_count, op, num),
            "duration" | "secs" => cmp_num(song.duration.max(0.) as u32, op, num),
            _ => song.matches(token),
        };
    }

    if let Some((field, value)) = lower.split_once(':') {
        let v = value.trim();
        return match field.trim() {
            "lossless" => song.is_lossless() == (v != "false" && v != "0"),
            "hires" | "hi-res" => song.is_hires() == (v != "false" && v != "0"),
            "dsd" => song.details.is_dsd == (v != "false" && v != "0"),
            "cue" => song.details.cue_audio_path.is_some() == (v != "false" && v != "0"),
            "favorite" | "fav" => song.favorite == (v != "false" && v != "0"),
            "unplayed" => (song.play_count == 0) == (v != "false" && v != "0"),
            "rg" | "replaygain" => {
                let has_rg = song.details.tags.contains_key("ReplayGain track")
                    || song.details.tags.contains_key("ReplayGain album");
                match v {
                    "missing" | "none" | "false" => !has_rg,
                    _ => has_rg,
                }
            }
            "format" | "codec" => song.details.format.to_lowercase().contains(v),
            "artist" => {
                song.artist.to_lowercase().contains(v)
                    || song.album_artist.to_lowercase().contains(v)
            }
            "album" => song.album.to_lowercase().contains(v),
            "genre" => song.genre.to_lowercase().contains(v),
            "composer" => {
                song.details.composer.to_lowercase().contains(v)
                    || song
                        .details
                        .tags
                        .get("Composer")
                        .is_some_and(|c| c.to_lowercase().contains(v))
            }
            "title" => song.title.to_lowercase().contains(v),
            _ => song.matches(token),
        };
    }

    song.matches(token)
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
