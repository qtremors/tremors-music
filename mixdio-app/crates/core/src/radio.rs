// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Find music in the library that goes well with a track, using local tags only.

use crate::{
    model::{Song, split_multi_value},
    text::natural_key,
};
use rand::Rng;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// Tracks by one artist in a mix, unless there is too little other music.
const PER_ARTIST: usize = 4;
/// Tracks heard this recently are less likely to come up again.
const RECENT_SECONDS: i64 = 12 * 60 * 60;

struct Seed {
    artists: HashSet<String>,
    genres: HashSet<String>,
    year: Option<u32>,
    album: (String, String),
    title: String,
}

fn lowercase_names(text: &str) -> impl Iterator<Item = String> {
    split_multi_value(text)
        .into_iter()
        .map(|name| name.to_lowercase())
        .filter(|name| !name.starts_with("unknown "))
}

/// Genres are often compound, such as `Indie Rock`, so words count as well as whole names.
fn genre_terms(song: &Song) -> HashSet<String> {
    lowercase_names(&song.genre)
        .flat_map(|genre| {
            let words: Vec<String> = genre
                .split([' ', '-', '/', '&'])
                .filter(|word| word.len() > 2)
                .map(str::to_owned)
                .collect();
            words.into_iter().chain([genre])
        })
        .collect()
}

impl Seed {
    fn new(song: &Song) -> Self {
        Self {
            artists: song
                .split_artists()
                .iter()
                .flat_map(|name| lowercase_names(name))
                .filter(|name| name != "various artists")
                .collect(),
            genres: genre_terms(song),
            year: song.year,
            album: (song.album.clone(), song.album_artist.clone()),
            title: natural_key(&song.title),
        }
    }

    /// How well a track fits. Zero means the tags show no connection.
    fn affinity(&self, song: &Song) -> f64 {
        let artist = song
            .split_artists()
            .iter()
            .any(|name| self.artists.contains(&name.to_lowercase()));
        let genres = genre_terms(song);
        let shared = genres.intersection(&self.genres).count();
        let genre = if self.genres.is_empty() || genres.is_empty() {
            0.
        } else {
            shared as f64 / self.genres.len().min(genres.len()) as f64
        };
        let mut score = genre * 4. + if artist { 3. } else { 0. };
        if score == 0. {
            return 0.;
        }
        if let (Some(a), Some(b)) = (self.year, song.year) {
            score += match a.abs_diff(b) {
                0..=3 => 1.5,
                4..=8 => 0.75,
                _ => 0.,
            };
        }
        if self.album.0 == song.album && self.album.1 == song.album_artist {
            // The rest of the album is one click away, so favour discovery.
            score *= 0.5;
        }
        score
    }
}

/// Choose up to `limit` tracks that go with `seed`, using the current time and a random source.
pub fn mix(songs: &[Arc<Song>], seed: &Song, avoid: &HashSet<i64>, limit: usize) -> Vec<Arc<Song>> {
    similar(
        songs,
        seed,
        avoid,
        limit,
        crate::model::now(),
        &mut rand::rng(),
    )
}

/// Choose up to `limit` tracks that go with `seed`, varied on every call. Tracks in `avoid` and
/// other copies of the seed are left out. Falls back to the wider library when little matches.
pub fn similar(
    songs: &[Arc<Song>],
    seed: &Song,
    avoid: &HashSet<i64>,
    limit: usize,
    now: i64,
    rng: &mut impl Rng,
) -> Vec<Arc<Song>> {
    let profile = Seed::new(seed);
    let seed_artist = seed.artist.to_lowercase();
    // Weighted sampling without replacement: the largest random keys win.
    let mut candidates: Vec<(bool, f64, &Arc<Song>)> = songs
        .iter()
        .filter(|song| song.id != seed.id && !avoid.contains(&song.id))
        .filter(|song| {
            natural_key(&song.title) != profile.title || song.artist.to_lowercase() != seed_artist
        })
        .map(|song| {
            let affinity = profile.affinity(song);
            let mut weight = if affinity > 0. { affinity.powi(2) } else { 0.2 };
            if song.favorite {
                weight *= 1.6;
            }
            if song
                .last_played
                .is_some_and(|played| now.saturating_sub(played) < RECENT_SECONDS)
            {
                weight *= 0.2;
            }
            let random: f64 = rng.random_range(f64::MIN_POSITIVE..1.);
            (affinity > 0., random.ln() / weight, song)
        })
        .collect();
    // Related music always comes before filler.
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)));

    let mut chosen: Vec<Arc<Song>> = Vec::with_capacity(limit);
    let mut held_back = Vec::new();
    let mut titles = HashSet::new();
    let mut per_artist: HashMap<String, usize> = HashMap::new();
    for (_, _, song) in candidates {
        if chosen.len() == limit {
            break;
        }
        let artist = song.artist.to_lowercase();
        // A second copy or format of the same recording adds nothing.
        if !titles.insert((natural_key(&song.title), artist.clone())) {
            continue;
        }
        let count = per_artist.entry(artist).or_default();
        if *count < PER_ARTIST {
            *count += 1;
            chosen.push(Arc::clone(song));
        } else {
            held_back.push(song);
        }
    }
    chosen.extend(
        held_back
            .into_iter()
            .take(limit - chosen.len())
            .map(Arc::clone),
    );
    space_artists(chosen, &seed_artist)
}

/// Avoid playing the same artist twice in a row where the selection allows it.
fn space_artists(mut remaining: Vec<Arc<Song>>, previous: &str) -> Vec<Arc<Song>> {
    let mut ordered = Vec::with_capacity(remaining.len());
    let mut last = previous.to_owned();
    while !remaining.is_empty() {
        let index = remaining
            .iter()
            .position(|song| song.artist.to_lowercase() != last)
            .unwrap_or(0);
        let song = remaining.remove(index);
        last = song.artist.to_lowercase();
        ordered.push(song);
    }
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{SeedableRng, rngs::StdRng};

    fn song(id: i64, artist: &str, genre: &str, year: u32) -> Arc<Song> {
        Arc::new(Song {
            id,
            title: format!("Track {id}"),
            artist: artist.into(),
            album_artist: artist.into(),
            album: format!("{artist} {year}"),
            genre: genre.into(),
            year: Some(year),
            ..Default::default()
        })
    }

    fn pick(songs: &[Arc<Song>], seed: &Song, avoid: &[i64], limit: usize) -> Vec<Arc<Song>> {
        let avoid = avoid.iter().copied().collect();
        similar(songs, seed, &avoid, limit, 0, &mut StdRng::seed_from_u64(4))
    }

    #[test]
    fn related_music_comes_first_and_artists_are_spaced() {
        let mut songs = Vec::new();
        for id in 0..30 {
            songs.push(song(id, &format!("Rock {}", id % 6), "Indie Rock", 2010));
        }
        for id in 30..60 {
            songs.push(song(id, &format!("Jazz {}", id % 6), "Jazz", 1960));
        }
        let mix = pick(&songs, &songs[0], &[1, 2], 15);
        assert_eq!(mix.len(), 15);
        assert!(mix.iter().all(|song| song.genre == "Indie Rock"));
        assert!(mix.iter().all(|song| ![0, 1, 2].contains(&song.id)));
        assert!(mix.windows(2).all(|pair| pair[0].artist != pair[1].artist));
        let unique: HashSet<_> = mix.iter().map(|song| song.id).collect();
        assert_eq!(unique.len(), 15);
    }

    #[test]
    fn small_or_untagged_libraries_still_give_a_mix() {
        let songs: Vec<_> = (0..8).map(|id| song(id, "Only artist", "", 2000)).collect();
        assert_eq!(pick(&songs, &songs[0], &[], 20).len(), 7);
        let strangers = vec![song(1, "A", "Folk", 1970), song(2, "B", "Techno", 1995)];
        assert_eq!(pick(&strangers, &strangers[0], &[], 5).len(), 1);
        assert!(pick(&[], &strangers[0], &[], 5).is_empty());
        assert!(pick(&songs, &songs[0], &[], 0).is_empty());
    }

    #[test]
    fn other_copies_of_the_seed_and_of_each_other_are_left_out() {
        let original = song(1, "Artist", "Pop", 2000);
        let copy = Arc::new(Song {
            id: 2,
            ..(*original).clone()
        });
        let other = song(3, "Other", "Pop", 2000);
        let other_copy = Arc::new(Song {
            id: 4,
            ..(*other).clone()
        });
        let mix = pick(
            &[original.clone(), copy, other, other_copy],
            &original,
            &[],
            10,
        );
        assert_eq!(mix.len(), 1);
        assert_eq!(mix[0].artist, "Other");
    }
}
