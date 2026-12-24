// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use mixdio_core::{model::Song, queue::Queue, settings::RepeatMode};
fn song(id: i64) -> Song {
    Song {
        id,
        title: id.to_string(),
        ..Default::default()
    }
}

#[test]
fn repeat_one_only_repeats_on_automatic_completion() {
    let mut q = Queue::default();
    q.replace(vec![song(1), song(2)], 0);
    q.repeat = RepeatMode::One;
    assert_eq!(q.next(true).unwrap().id, 1);
    assert_eq!(q.next(false).unwrap().id, 2);
    assert_eq!(q.next(true).unwrap().id, 2);
    assert!(q.next(false).is_none());
}
#[test]
fn repeat_all_wraps_and_off_stops_at_queue_end() {
    let mut q = Queue::default();
    q.replace(vec![song(1), song(2)], 1);
    assert!(q.next(true).is_none());
    q.repeat = RepeatMode::All;
    assert_eq!(q.next(true).unwrap().id, 1);
    assert_eq!(q.previous().unwrap().id, 2);
}
#[test]
fn duplicate_song_ids_have_distinct_queue_positions() {
    let mut q = Queue::default();
    q.replace(vec![song(1), song(2), song(1)], 2);
    assert_eq!(q.current_index(), Some(2));
    q.set_shuffle(true);
    assert_eq!(q.current_index(), Some(0));
    q.set_shuffle(false);
    assert_eq!(q.current_index(), Some(2));
    assert_eq!(q.current().unwrap().id, 1);
}
#[test]
fn shuffle_preserves_current_and_restores_original_order() {
    let mut q = Queue::default();
    q.replace((0..30).map(song).collect(), 17);
    q.set_shuffle(true);
    assert_eq!(q.current().unwrap().id, 17);
    let mut shuffled = q.ordered().iter().map(|s| s.id).collect::<Vec<_>>();
    shuffled.sort();
    assert_eq!(shuffled, (0..30).collect::<Vec<_>>());
    q.set_shuffle(false);
    assert_eq!(q.current_index(), Some(17));
    assert_eq!(
        q.ordered().iter().map(|s| s.id).collect::<Vec<_>>(),
        (0..30).collect::<Vec<_>>()
    );
}
#[test]
fn removing_before_current_keeps_current_track_and_removing_current_selects_next() {
    let mut q = Queue::default();
    q.replace(vec![song(1), song(2), song(3)], 1);
    assert!(!q.remove(0));
    assert_eq!(q.current().unwrap().id, 2);
    assert_eq!(q.current_index(), Some(0));
    assert!(q.remove(0));
    assert_eq!(q.current().unwrap().id, 3);
    assert!(q.remove(0));
    assert!(q.current().is_none());
    assert!(q.is_empty());
}
#[test]
fn empty_and_invalid_queue_operations_are_safe() {
    let mut q = Queue::default();
    assert!(q.next(true).is_none());
    assert!(q.previous().is_none());
    q.set_shuffle(true);
    q.replace(Vec::<Song>::new(), 0);
    assert!(!q.remove(0));
    assert!(q.select(999).is_none());
    q.append(song(1));
    assert_eq!(q.next(false).unwrap().id, 1);
    q.clear();
    assert!(q.current().is_none());
}

#[test]
fn preloading_peeks_without_advancing_the_queue() {
    use mixdio_core::settings::RepeatMode;
    let mut queue = mixdio_core::queue::Queue::default();
    queue.replace(
        (1..=3)
            .map(|id| mixdio_core::model::Song {
                id,
                ..Default::default()
            })
            .collect(),
        0,
    );
    for repeat in [RepeatMode::Off, RepeatMode::All, RepeatMode::One] {
        queue.repeat = repeat;
        for index in 0..3 {
            queue.select(index);
            let before = queue.current_index();
            let peek = queue.peek_next(true).map(|s| s.id);
            let mut advanced = queue.clone();
            assert_eq!(peek, advanced.next(true).map(|s| s.id));
            assert_eq!(queue.current_index(), before);
        }
    }
}

fn ids(queue: &Queue) -> Vec<i64> {
    queue.ordered().iter().map(|song| song.id).collect()
}

fn shared(ids: &[i64]) -> Vec<std::sync::Arc<Song>> {
    ids.iter().map(|id| song(*id).into()).collect()
}

#[test]
fn several_tracks_queued_next_keep_their_order() {
    let mut q = Queue::default();
    q.play_all_next(shared(&[1, 2]));
    assert_eq!(ids(&q), [1, 2]);
    q.select(0);
    q.play_all_next(shared(&[5, 6, 7]));
    assert_eq!(ids(&q), [1, 5, 6, 7, 2]);
    assert_eq!(q.current().unwrap().id, 1);
}

#[test]
fn tracks_dropped_into_the_queue_land_together_without_moving_the_current_one() {
    for shuffle in [false, true] {
        let mut q = Queue::default();
        q.replace(vec![song(1), song(2), song(3)], 1);
        q.set_shuffle(shuffle);
        let current = q.current().unwrap().id;
        let end = q.len();
        q.insert_at(end - 1, shared(&[8, 9]));
        assert_eq!(ids(&q)[end - 1..end + 1], [8, 9]);
        assert_eq!(q.current().unwrap().id, current);
        assert_eq!(q.len(), 5);
        q.insert_at(99, shared(&[10]));
        assert_eq!(ids(&q).last(), Some(&10));
    }
}
