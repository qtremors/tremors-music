// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Bounded artwork cache. Covers decode on background threads at the size they are shown, and
//! images that have left the screen are released once the cache exceeds its budget.

use super::*;
use gpui_kit::{Asset, ImageCacheError, RenderImage};
use std::{cell::RefCell, collections::HashMap};

/// Decoded pixels kept in memory. The renderer holds a matching GPU copy.
const BUDGET_BYTES: usize = 80 * 1024 * 1024;
/// Failed loads carry a small weight so they are eventually retried.
const FAILED_BYTES: usize = 4 * 1024;

const ROW_EDGE: u32 = 128;
const TILE_EDGE: u32 = 256;
const FULL_EDGE: u32 = 512;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CoverKey {
    path: PathBuf,
    edge: u32,
}

/// Smallest stored size that stays sharp when shown at `size` physical pixels.
fn edge_for(size: f32) -> u32 {
    match size.ceil() as u32 {
        0..=ROW_EDGE => ROW_EDGE,
        129..=TILE_EDGE => TILE_EDGE,
        _ => FULL_EDGE,
    }
}

type CoverResult = Result<Arc<RenderImage>, ImageCacheError>;

enum CoverLoader {}

impl Asset for CoverLoader {
    type Source = CoverKey;
    type Output = CoverResult;

    // The trait needs a `'static` future, which `async fn` would tie to `cx`.
    #[allow(clippy::manual_async_fn)]
    fn load(
        source: Self::Source,
        _: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            let cover = mixdio_core::scanner::load_cover_bgra(&source.path, source.edge)?;
            let buffer = image::RgbaImage::from_raw(cover.width, cover.height, cover.pixels)
                .ok_or_else(|| anyhow::anyhow!("Unexpected cover dimensions"))?;
            Ok(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
        }
    }
}

struct Entry {
    /// Last frame each region of the window drew this cover in.
    seen: Vec<(Region, u64)>,
    /// When it was last drawn anywhere, to release the oldest first.
    used: u64,
    bytes: usize,
}

/// A part of the window that draws on its own, identified by its view.
type Region = u64;

/// Tracks which covers each frame used, independent of how they are decoded or drawn. Regions
/// count their own frames, because one that has not changed is still on screen without drawing.
struct Usage<K> {
    entries: HashMap<K, Entry>,
    frames: HashMap<Region, u64>,
    clock: u64,
}

impl<K> Default for Usage<K> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            frames: HashMap::new(),
            clock: 0,
        }
    }
}

impl<K: Clone + Eq + std::hash::Hash> Usage<K> {
    fn begin(&mut self, region: Region) {
        self.clock += 1;
        *self.frames.entry(region).or_default() += 1;
    }

    fn touch(&mut self, region: Region, key: &K, bytes: usize) {
        let frame = self.frames.get(&region).copied().unwrap_or_default();
        let used = self.clock;
        if let Some(entry) = self.entries.get_mut(key) {
            entry.used = used;
            entry.bytes = bytes;
            match entry.seen.iter_mut().find(|(seen, _)| *seen == region) {
                Some((_, seen)) => *seen = frame,
                None => entry.seen.push((region, frame)),
            }
        } else {
            let seen = vec![(region, frame)];
            self.entries
                .insert(key.clone(), Entry { seen, used, bytes });
        }
    }

    /// Least recently shown covers to release. Anything drawn in the last two frames of a region
    /// may still be on screen and is never returned, even when it alone exceeds the budget. Covers
    /// that left the screen before they finished loading have no size yet and are always returned.
    fn expired(&mut self, budget: usize) -> Vec<K> {
        let mut total: usize = self.entries.values().map(|entry| entry.bytes).sum();
        if total <= budget && self.entries.values().all(|entry| entry.bytes > 0) {
            return Vec::new();
        }
        let frames = &self.frames;
        let visible = |entry: &Entry| {
            entry
                .seen
                .iter()
                .any(|(region, seen)| frames.get(region).is_some_and(|now| seen + 2 > *now))
        };
        let mut idle: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, entry)| !visible(entry))
            .map(|(key, entry)| (entry.used, entry.bytes, key.clone()))
            .collect();
        idle.sort_unstable_by_key(|(used, _, _)| *used);
        let mut expired = Vec::new();
        for (_, bytes, key) in idle {
            if total <= budget && bytes > 0 {
                continue;
            }
            total -= bytes;
            self.entries.remove(&key);
            expired.push(key);
        }
        expired
    }
}

#[derive(Default)]
struct CoverCache(RefCell<Usage<CoverKey>>);

impl Global for CoverCache {}

/// Image source for a cached cover, decoded for the given display size in logical pixels.
pub(super) fn cover_image(path: PathBuf, size: f32) -> Img {
    img(move |window: &mut Window, cx: &mut App| {
        let key = CoverKey {
            path: path.clone(),
            edge: edge_for(size * window.scale_factor()),
        };
        let result = window.use_asset::<CoverLoader>(&key, cx);
        let bytes = match &result {
            Some(Ok(image)) => {
                let size = image.size(0);
                (size.width.0.max(0) as usize) * (size.height.0.max(0) as usize) * 4
            }
            Some(Err(_)) => FAILED_BYTES,
            None => 0,
        };
        if let Some(cache) = cx.try_global::<CoverCache>() {
            let region = window.current_view().as_u64();
            cache.0.borrow_mut().touch(region, &key, bytes);
        }
        result
    })
}

/// Mark the start of a region's render so visible covers can be told apart from idle ones.
pub(super) fn begin_frame(region: EntityId, cx: &mut App) {
    if !cx.has_global::<CoverCache>() {
        cx.set_global(CoverCache::default());
    }
    let cache = cx.global::<CoverCache>();
    cache.0.borrow_mut().begin(region.as_u64());
}

/// A region left the screen, so nothing it drew is visible any more.
pub(super) fn end_frames(region: EntityId, cx: &mut App) {
    if let Some(cache) = cx.try_global::<CoverCache>() {
        cache.0.borrow_mut().frames.remove(&region.as_u64());
    }
}

/// Release idle covers beyond the memory budget. Call between frames.
pub(super) fn trim(window: &mut Window, cx: &mut App) {
    release(BUDGET_BYTES, window, cx);
}

/// Release every cover that no region shows.
pub(super) fn release_idle(window: &mut Window, cx: &mut App) {
    release(0, window, cx);
}

fn release(budget: usize, window: &mut Window, cx: &mut App) {
    let Some(cache) = cx.try_global::<CoverCache>() else {
        return;
    };
    let expired = cache.0.borrow_mut().expired(budget);
    for key in expired {
        if let Some(Ok(image)) = cx.fetch_asset::<CoverLoader>(&key) {
            cx.drop_image(image, Some(window));
        }
        cx.remove_asset::<CoverLoader>(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::{FULL_EDGE, ROW_EDGE, TILE_EDGE, Usage, edge_for};

    #[test]
    fn rows_tiles_and_cards_decode_at_different_sizes() {
        assert_eq!(edge_for(38.), ROW_EDGE);
        assert_eq!(edge_for(38. * 2.), ROW_EDGE);
        assert_eq!(edge_for(200.), TILE_EDGE);
        assert_eq!(edge_for(200. * 2.), FULL_EDGE);
        assert_eq!(edge_for(4000.), FULL_EDGE);
    }

    const PAGE: u64 = 1;
    const SIDE: u64 = 2;

    #[test]
    fn oldest_covers_expire_first_and_only_down_to_the_budget() {
        let mut usage = Usage::default();
        for id in 0..10 {
            usage.begin(PAGE);
            usage.touch(PAGE, &id, 10);
        }
        assert!(usage.expired(100).is_empty());
        assert_eq!(usage.expired(70), vec![0, 1, 2]);
        assert_eq!(usage.entries.len(), 7);
        usage.begin(PAGE);
        usage.touch(PAGE, &3, 10);
        for _ in 0..5 {
            usage.begin(PAGE);
        }
        assert_eq!(usage.expired(60), vec![4], "3 was shown again recently");
    }

    #[test]
    fn unfinished_covers_are_cancelled_once_they_leave_the_screen() {
        let mut usage = Usage::default();
        usage.begin(PAGE);
        usage.touch(PAGE, &1, 0);
        usage.touch(PAGE, &2, 10);
        assert!(usage.expired(100).is_empty());
        usage.begin(PAGE);
        usage.begin(PAGE);
        assert_eq!(usage.expired(100), vec![1]);
    }

    #[test]
    fn covers_on_screen_survive_even_over_budget() {
        let mut usage = Usage::default();
        usage.begin(PAGE);
        for id in 0..10 {
            usage.touch(PAGE, &id, 10);
        }
        assert!(usage.expired(0).is_empty());
        usage.begin(PAGE);
        assert!(usage.expired(0).is_empty());
        usage.begin(PAGE);
        assert_eq!(usage.expired(0).len(), 10);
    }

    #[test]
    fn a_region_that_does_not_redraw_keeps_its_covers() {
        let mut usage = Usage::default();
        usage.begin(SIDE);
        usage.touch(SIDE, &1, 10);
        for _ in 0..20 {
            usage.begin(PAGE);
            usage.touch(PAGE, &2, 10);
        }
        assert!(usage.expired(0).is_empty(), "both are on screen");
        // The side region closes. Its cover goes, unless the page shows it too.
        usage.touch(PAGE, &1, 10);
        usage.frames.remove(&SIDE);
        assert!(usage.expired(0).is_empty());
        usage.begin(PAGE);
        usage.touch(PAGE, &2, 10);
        usage.begin(PAGE);
        usage.touch(PAGE, &2, 10);
        assert_eq!(usage.expired(0), vec![1]);
    }
}
