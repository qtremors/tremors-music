// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Track table geometry shared by the header and rows. The title always keeps usable space:
//! secondary columns fold away as the window narrows or the side panel opens.

use super::*;

pub(super) const SIDEBAR_WIDTH: f32 = 236.;
pub(super) const DRAWER_WIDTH: f32 = 320.;

pub(super) const NUMBER: f32 = 34.;
pub(super) const ARTWORK: f32 = 38.;
pub(super) const FORMAT: f32 = 124.;
pub(super) const TIME: f32 = 44.;
const CHECKBOX: f32 = 16.;
const ARTIST: f32 = 140.;
const ALBUM: f32 = 150.;
const MIN_TITLE: f32 = 180.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TableColumns {
    /// Separate artist and album widths, or `None` when they share the title cell.
    pub details: Option<(f32, f32)>,
    pub format: bool,
    /// Inline move buttons on queue and playlist rows. The track menu always offers them.
    pub reorder: bool,
    pub actions: f32,
}

#[derive(Clone, Copy)]
pub(super) struct TableContent {
    pub details: bool,
    pub curated: bool,
    pub artwork: bool,
    pub selecting: bool,
}

impl TableColumns {
    pub fn new(available: f32, gap: f32, content: TableContent) -> Self {
        let mut title = available - (NUMBER + gap) - (TIME + gap);
        if content.artwork {
            title -= ARTWORK + gap;
        }
        if content.selecting {
            title -= CHECKBOX + gap;
        }
        let actions = |reorder| match (content.curated, reorder) {
            (false, _) => 48.,
            (true, false) => 74.,
            (true, true) => 124.,
        };
        let reorder =
            content.curated && title - (actions(true) + gap) - (FORMAT + gap) >= MIN_TITLE;
        title -= actions(reorder) + gap;
        let both = ARTIST + ALBUM + 2. * gap + FORMAT + gap;
        let details = (content.details && title - both >= MIN_TITLE).then(|| {
            // Share extra room so long names are not cut off in a wide window.
            let spare = title - both - MIN_TITLE;
            (
                ARTIST + (spare * 0.25).min(120.),
                ALBUM + (spare * 0.25).min(140.),
            )
        });
        Self {
            details,
            format: details.is_some() || title - (FORMAT + gap) >= MIN_TITLE,
            reorder,
            actions: actions(reorder),
        }
    }
}

impl MusicApp {
    pub(in crate::ui) fn drawer_width(&self) -> f32 {
        if self.right_drawer.is_some() {
            DRAWER_WIDTH
        } else {
            0.
        }
    }

    pub(in crate::ui) fn table_columns(&self, window: &Window) -> TableColumns {
        let rem = f32::from(window.rem_size());
        // Page (px_8) and row (px_3) padding on both sides.
        let padding = 2. * (2. + 0.75) * rem;
        TableColumns::new(
            f32::from(window.viewport_size().width) - SIDEBAR_WIDTH - self.drawer_width() - padding,
            0.75 * rem,
            TableContent {
                details: !matches!(
                    self.page,
                    Page::Album(..) | Page::Search | Page::Queue | Page::Playlist(_)
                ),
                curated: matches!(self.page, Page::Queue | Page::Playlist(_)),
                artwork: self.preferences.show_artwork,
                selecting: self.selection_mode,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{ARTWORK, CHECKBOX, DRAWER_WIDTH, FORMAT, NUMBER, SIDEBAR_WIDTH, TIME};
    use super::{TableColumns, TableContent};

    const GAP: f32 = 10.5;

    fn title_width(available: f32, content: TableContent) -> f32 {
        let columns = TableColumns::new(available, GAP, content);
        let mut used = NUMBER + TIME + columns.actions + 3. * GAP;
        if content.artwork {
            used += ARTWORK + GAP;
        }
        if content.selecting {
            used += CHECKBOX + GAP;
        }
        if let Some((artist, album)) = columns.details {
            used += artist + album + 2. * GAP;
        }
        if columns.format {
            used += FORMAT + GAP;
        }
        available - used
    }

    #[test]
    fn title_stays_readable_at_every_supported_width() {
        // Minimum window with the side panel open, up to an ultrawide display.
        for width in (980..=3440).step_by(20) {
            for drawer in [0., DRAWER_WIDTH] {
                let available = width as f32 - SIDEBAR_WIDTH - drawer - 77.;
                for details in [false, true] {
                    for curated in [false, true] {
                        for selecting in [false, true] {
                            let title = title_width(
                                available,
                                TableContent {
                                    details: details && !curated,
                                    curated,
                                    artwork: true,
                                    selecting,
                                },
                            );
                            assert!(title >= 85., "{width} {drawer} {curated}: {title}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn default_window_shows_all_columns_until_the_panel_opens() {
        let songs = TableContent {
            details: true,
            curated: false,
            artwork: true,
            selecting: false,
        };
        let closed = TableColumns::new(1200. - SIDEBAR_WIDTH - 77., GAP, songs);
        assert!(closed.details.is_some() && closed.format);
        let open = TableColumns::new(1200. - SIDEBAR_WIDTH - DRAWER_WIDTH - 77., GAP, songs);
        assert!(open.details.is_none() && open.format);
    }
}
