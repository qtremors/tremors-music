// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use crate::{model::Song, settings::RepeatMode};
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct QueueState {
    pub song_ids: Vec<i64>,
    pub order: Vec<usize>,
    pub cursor: Option<usize>,
    pub position: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Queue {
    tracks: Vec<Arc<Song>>,
    order: Vec<usize>,
    cursor: Option<usize>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
}

impl Queue {
    pub fn replace<S: Into<Arc<Song>>>(&mut self, tracks: Vec<S>, selected: usize) {
        self.tracks = tracks.into_iter().map(Into::into).collect();
        self.order = (0..self.tracks.len()).collect();
        self.cursor = if selected < self.tracks.len() {
            Some(selected)
        } else {
            None
        };
        if self.shuffle {
            self.reshuffle();
        }
    }

    pub fn current(&self) -> Option<&Arc<Song>> {
        self.cursor
            .and_then(|i| self.order.get(i))
            .and_then(|i| self.tracks.get(*i))
    }

    pub fn current_index(&self) -> Option<usize> {
        self.cursor
    }
    pub fn len(&self) -> usize {
        self.order.len()
    }
    /// Whether nothing follows the current track.
    pub fn at_end(&self) -> bool {
        self.repeat == RepeatMode::Off
            && self
                .cursor
                .is_some_and(|cursor| cursor + 1 >= self.order.len())
    }

    /// Total length of the tracks after the current one.
    pub fn remaining(&self) -> f64 {
        let start = self.cursor.map_or(0, |cursor| cursor + 1);
        self.order
            .iter()
            .skip(start)
            .filter_map(|index| self.tracks.get(*index))
            .map(|song| song.duration.max(0.))
            .sum()
    }

    /// Drop everything after the current track.
    pub fn clear_upcoming(&mut self) {
        let keep = self.cursor.map_or(0, |cursor| cursor + 1);
        self.keep_positions(|position| position < keep);
    }

    /// Drop repeated tracks, keeping the current one and otherwise the first of each.
    pub fn remove_duplicates(&mut self) -> usize {
        let before = self.order.len();
        let current = self.current().map(|song| song.id);
        let mut seen: std::collections::HashSet<i64> = current.into_iter().collect();
        let cursor = self.cursor;
        let keep: Vec<bool> = (0..before)
            .map(|position| {
                Some(position) == cursor
                    || self.get(position).is_some_and(|song| seen.insert(song.id))
            })
            .collect();
        self.keep_positions(|position| keep[position]);
        before - self.order.len()
    }

    /// Rebuild the queue from the play-order positions that pass `keep`.
    fn keep_positions(&mut self, keep: impl Fn(usize) -> bool) {
        let kept: Vec<usize> = (0..self.order.len()).filter(|p| keep(*p)).collect();
        self.cursor = self
            .cursor
            .and_then(|cursor| kept.iter().position(|position| *position == cursor));
        // Keep the unshuffled order of the tracks that remain.
        let mut sources: Vec<usize> = kept.iter().map(|position| self.order[*position]).collect();
        let order = sources.clone();
        sources.sort_unstable();
        self.order = order
            .iter()
            .filter_map(|source| sources.binary_search(source).ok())
            .collect();
        self.tracks = sources
            .iter()
            .map(|source| Arc::clone(&self.tracks[*source]))
            .collect();
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
    /// Track at a position in play order.
    pub fn get(&self, index: usize) -> Option<&Arc<Song>> {
        self.order.get(index).and_then(|i| self.tracks.get(*i))
    }
    pub fn ordered(&self) -> Vec<Arc<Song>> {
        self.order.iter().map(|i| self.tracks[*i].clone()).collect()
    }

    pub fn select(&mut self, index: usize) -> Option<Arc<Song>> {
        if index >= self.order.len() {
            return None;
        }
        self.cursor = Some(index);
        self.current().cloned()
    }

    pub fn peek_next(&self, automatic: bool) -> Option<&Arc<Song>> {
        if automatic && self.repeat == RepeatMode::One {
            return self.current();
        }
        let next = self.cursor.map_or(0, |i| i + 1);
        let index = if next < self.len() {
            next
        } else if self.repeat == RepeatMode::All {
            0
        } else {
            return None;
        };
        self.order
            .get(index)
            .and_then(|index| self.tracks.get(*index))
    }

    pub fn next(&mut self, automatic: bool) -> Option<Arc<Song>> {
        if self.is_empty() {
            return None;
        }
        if automatic && self.repeat == RepeatMode::One {
            return self.current().cloned();
        }
        let next = self.cursor.map_or(0, |i| i + 1);
        if next < self.len() {
            self.cursor = Some(next);
        } else if self.repeat == RepeatMode::All {
            self.cursor = Some(0);
        } else {
            return None;
        }
        self.current().cloned()
    }

    pub fn previous(&mut self) -> Option<Arc<Song>> {
        if self.is_empty() {
            return None;
        }
        let current = self.cursor.unwrap_or(0);
        self.cursor = Some(if current > 0 {
            current - 1
        } else if self.repeat == RepeatMode::All {
            self.len() - 1
        } else {
            0
        });
        self.current().cloned()
    }

    pub fn set_shuffle(&mut self, shuffle: bool) {
        if self.shuffle == shuffle {
            return;
        }
        let current = self.cursor.map(|i| self.order[i]);
        self.shuffle = shuffle;
        if shuffle {
            self.reshuffle();
        } else {
            self.order = (0..self.tracks.len()).collect();
            self.cursor = current;
        }
    }

    fn reshuffle(&mut self) {
        let current = self.cursor.map(|i| self.order[i]);
        self.order.shuffle(&mut rand::rng());
        if let Some(current) = current {
            if let Some(index) = self.order.iter().position(|i| *i == current) {
                self.order.swap(0, index);
            }
            self.cursor = Some(0);
        }
    }

    pub fn append(&mut self, song: impl Into<Arc<Song>>) {
        self.order.push(self.tracks.len());
        self.tracks.push(song.into());
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.len() {
            return false;
        }
        let current_removed = self.cursor == Some(index);
        let source = self.order.remove(index);
        self.tracks.remove(source);
        for item in &mut self.order {
            if *item > source {
                *item -= 1;
            }
        }
        self.cursor = match self.cursor {
            _ if self.is_empty() => None,
            Some(cursor) if cursor > index => Some(cursor - 1),
            Some(cursor) => Some(cursor.min(self.len() - 1)),
            None => None,
        };
        current_removed
    }

    pub fn play_next(&mut self, song: impl Into<Arc<Song>>) {
        let source = self
            .cursor
            .map(|i| self.order[i] + 1)
            .unwrap_or(self.tracks.len());
        self.tracks.insert(source, song.into());
        for item in &mut self.order {
            if *item >= source {
                *item += 1;
            }
        }
        let target = self.cursor.map_or(self.order.len(), |i| i + 1);
        self.order.insert(target, source);
    }

    /// Queue tracks after the current one, keeping their order.
    pub fn play_all_next(&mut self, songs: Vec<Arc<Song>>) {
        if self.cursor.is_none() {
            for song in songs {
                self.append(song);
            }
        } else {
            for song in songs.into_iter().rev() {
                self.play_next(song);
            }
        }
    }

    /// Add tracks so that the first of them ends up at a position in the play order.
    pub fn insert_at(&mut self, index: usize, songs: Vec<Arc<Song>>) {
        for (offset, song) in songs.into_iter().enumerate() {
            self.append(song);
            let last = self.len() - 1;
            self.move_to(last, (index + offset).min(last));
        }
    }

    pub fn move_to(&mut self, from: usize, to: usize) {
        if from >= self.len() || to >= self.len() || from == to {
            return;
        }
        if !self.shuffle && self.order.iter().enumerate().all(|(i, v)| i == *v) {
            let current = self.cursor;
            let track = self.tracks.remove(from);
            self.tracks.insert(to, track);
            self.cursor = current.map(|c| {
                if c == from {
                    to
                } else if from < c && c <= to {
                    c - 1
                } else if to <= c && c < from {
                    c + 1
                } else {
                    c
                }
            });
            return;
        }
        let current = self.cursor.map(|i| self.order[i]);
        let source = self.order.remove(from);
        self.order.insert(to, source);
        self.cursor = current.and_then(|i| self.order.iter().position(|v| *v == i));
        if !self.shuffle {
            let current = self.cursor;
            self.tracks = self.ordered();
            self.order = (0..self.tracks.len()).collect();
            self.cursor = current;
        }
    }

    pub fn state(&self, position: f64) -> QueueState {
        QueueState {
            song_ids: self.tracks.iter().map(|s| s.id).collect(),
            order: self.order.clone(),
            cursor: self.cursor,
            position: if position.is_finite() {
                position.max(0.)
            } else {
                0.
            },
        }
    }

    pub fn restore(&mut self, saved: &QueueState, songs: &[Arc<Song>]) -> f64 {
        let by_id: std::collections::HashMap<_, _> = songs.iter().map(|s| (s.id, s)).collect();
        let mut remap = vec![None; saved.song_ids.len()];
        self.tracks.clear();
        for (index, id) in saved.song_ids.iter().enumerate() {
            if let Some(song) = by_id.get(id) {
                remap[index] = Some(self.tracks.len());
                self.tracks.push(Arc::clone(song));
            }
        }
        let mut valid = saved.order.clone();
        valid.sort_unstable();
        let order = if valid == (0..saved.song_ids.len()).collect::<Vec<_>>() {
            saved.order.clone()
        } else {
            (0..saved.song_ids.len()).collect()
        };
        let current_source = saved.cursor.and_then(|i| order.get(i)).copied();
        self.order = order.iter().filter_map(|i| remap[*i]).collect();
        self.cursor = current_source
            .and_then(|i| remap[i])
            .and_then(|source| self.order.iter().position(|i| *i == source));
        if self.cursor.is_some() && saved.position.is_finite() {
            saved
                .position
                .max(0.)
                .min(self.current().map_or(0., |s| s.duration.max(0.)))
        } else {
            0.
        }
    }

    /// Take over changes to the library. Tracks opened from outside it stay.
    pub fn reconcile(&mut self, songs: &[Arc<Song>]) -> bool {
        let by_id: std::collections::HashMap<_, _> = songs.iter().map(|s| (s.id, s)).collect();
        let by_path: std::collections::HashMap<_, _> =
            if self.tracks.iter().any(|song| song.is_outside()) {
                songs.iter().map(|s| (s.path.clone(), s)).collect()
            } else {
                Default::default()
            };
        let mut remap = vec![None; self.tracks.len()];
        let mut next_tracks = Vec::with_capacity(self.tracks.len());
        for (old_index, song) in self.tracks.drain(..).enumerate() {
            let kept = if song.is_outside() {
                // The library may have gained the file since it was opened.
                Some(by_path.get(&song.path).map_or(song, |s| Arc::clone(s)))
            } else {
                by_id.get(&song.id).map(|s| Arc::clone(s))
            };
            if let Some(kept) = kept {
                remap[old_index] = Some(next_tracks.len());
                next_tracks.push(kept);
            }
        }
        let mut current_removed = false;
        let mut next_order = Vec::with_capacity(self.order.len());
        let mut next_cursor = None;
        for (pos, &source) in self.order.iter().enumerate() {
            if let Some(mapped) = remap[source] {
                if self.cursor == Some(pos) || (current_removed && next_cursor.is_none()) {
                    next_cursor = Some(next_order.len());
                }
                next_order.push(mapped);
            } else if self.cursor == Some(pos) {
                current_removed = true;
            }
        }
        if current_removed && next_cursor.is_none() && !next_order.is_empty() {
            next_cursor = Some(next_order.len() - 1);
        }
        self.tracks = next_tracks;
        self.order = next_order;
        self.cursor = next_cursor;
        current_removed
    }

    pub fn clear(&mut self) {
        self.tracks.clear();
        self.order.clear();
        self.cursor = None;
    }
}
