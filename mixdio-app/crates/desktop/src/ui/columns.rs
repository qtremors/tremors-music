// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Track table geometry shared by the header and rows. The title always keeps usable space:
//! secondary columns fold away as the window narrows or the side panel opens.

use super::*;

pub(super) const SIDEBAR_WIDTH: f32 = 236.;
pub(super) const DRAWER_WIDTH: f32 = 320.;

/// The dock floats over the page. Scrolling areas end with this much room so their last entries
/// can always be brought above it.
pub(super) const DOCK_SPACE: f32 = DOCK_GAP + DOCK_HEIGHT + DOCK_MARGIN;
/// Title and second line below the artwork of a card, with its padding.
pub(super) const CARD_TEXT: f32 = 50.;
pub(super) const DOCK_GAP: f32 = 8.;
pub(super) const DOCK_MARGIN: f32 = 14.;
const DOCK_HEIGHT: f32 = 78.;
const DOCK_MAX_WIDTH: f32 = 1240.;
/// Beside an open side panel, the dock keeps to the page if at least this much is left.
const DOCK_ROOMY: f32 = 860.;

pub(super) const NUMBER: f32 = 34.;
pub(super) const ARTWORK: f32 = 38.;
pub(super) const FORMAT: f32 = 124.;
pub(super) const TIME: f32 = 44.;
const CHECKBOX: f32 = 16.;
const MIN_TITLE: f32 = 180.;

/// Columns are given up in this order, last first, as space runs out. Artist and album go
/// together, because a row then shows both below the title.
const PRIORITY: [&[Column]; 8] = [
    &[Column::Format],
    &[Column::Artist, Column::Album],
    &[Column::Year],
    &[Column::Plays],
    &[Column::Genre],
    &[Column::Added],
    &[Column::LastPlayed],
    &[Column::Size],
];

fn column_width(column: Column) -> f32 {
    match column {
        Column::Artist => 140.,
        Column::Album => 150.,
        Column::Genre => 110.,
        Column::Year => 48.,
        Column::Plays => 52.,
        Column::LastPlayed | Column::Added => 92.,
        Column::Size => 70.,
        Column::Format => FORMAT,
    }
}

/// Numbers line up on the right, names on the left.
pub(super) fn aligns_right(column: Column) -> bool {
    !matches!(column, Column::Artist | Column::Album | Column::Genre)
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct TableColumns {
    /// Optional columns that fit, in display order, with their widths.
    pub columns: Vec<(Column, f32)>,
    /// Inline move buttons on queue and playlist rows. The track menu always offers them.
    pub reorder: bool,
    pub actions: f32,
}

#[derive(Clone, Copy)]
pub(super) struct TableContent<'a> {
    pub columns: &'a [Column],
    /// Queue and playlist rows can be removed, and moved while in their own order.
    pub curated: bool,
    pub movable: bool,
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
        let reorder = content.curated
            && content.movable
            && title - (actions(true) + gap) - (FORMAT + gap) >= MIN_TITLE;
        title -= actions(reorder) + gap;
        let mut columns: Vec<(Column, f32)> = Vec::new();
        for group in PRIORITY {
            let wanted = group.iter().filter(|c| content.columns.contains(c));
            let width: f32 = wanted.clone().map(|c| column_width(*c) + gap).sum();
            if width == 0. {
                continue;
            }
            if title - width < MIN_TITLE {
                break;
            }
            title -= width;
            columns.extend(wanted.map(|c| (*c, column_width(*c))));
        }
        columns.sort_unstable_by_key(|(column, _)| *column);
        // Share extra room so long names are not cut off in a wide window.
        let spare = title - MIN_TITLE;
        for (column, width) in &mut columns {
            if !aligns_right(*column) {
                *width += (spare * 0.2).clamp(0., 130.);
            }
        }
        Self {
            columns,
            reorder,
            actions: actions(reorder),
        }
    }

    pub fn shows(&self, column: Column) -> bool {
        self.columns.iter().any(|(shown, _)| *shown == column)
    }
}

/// Cells of a grid and the space around them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Grid {
    pub columns: usize,
    pub cell: f32,
    pub gap: f32,
}

impl Grid {
    pub fn new(available: f32, gap: f32, layout: Layout) -> Self {
        let target = match layout {
            Layout::LargeGrid => 236.,
            Layout::SmallGrid => 128.,
            _ => 172.,
        };
        let columns = ((available + gap) / (target + gap)).round().max(2.);
        Self {
            columns: columns as usize,
            cell: (available - gap * (columns - 1.)) / columns,
            gap,
        }
    }
}

/// Widths of the columns in a list of collections. Zero hides one that does not fit.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CollectionColumns {
    pub artist: f32,
    pub year: f32,
    pub albums: f32,
    pub tracks: f32,
    pub time: f32,
    pub plays: f32,
}

impl CollectionColumns {
    pub fn new(available: f32, gap: f32, kind: ViewKind) -> Self {
        let records = matches!(kind, ViewKind::Albums | ViewKind::ArtistAlbums);
        let mut columns = Self::default();
        let mut title = available - ARTWORK - gap - 60.;
        let mut take = |width: f32| {
            if title - width - gap >= MIN_TITLE {
                title -= width + gap;
                width
            } else {
                0.
            }
        };
        columns.tracks = take(64.);
        columns.time = take(76.);
        if records {
            columns.artist = take(180.);
            columns.year = take(48.);
        } else if !matches!(kind, ViewKind::Playlists) {
            columns.albums = take(64.);
        }
        columns.plays = take(56.);
        columns
    }
}

fn dock_frame(page: f32, drawer: f32) -> (f32, f32) {
    let (right, room) = if page >= DOCK_ROOMY {
        (drawer, page)
    } else {
        (0., page + drawer)
    };
    let width = room.min(DOCK_MAX_WIDTH);
    (right + (room - width) / 2., width)
}

impl MusicApp {
    pub(in crate::ui) fn drawer_width(&self) -> f32 {
        if self.right_drawer.is_some() {
            DRAWER_WIDTH
        } else {
            0.
        }
    }

    /// Width of the page, between the sidebar and the side panel.
    pub(in crate::ui) fn page_width(&self, window: &Window) -> f32 {
        f32::from(window.viewport_size().width) - SIDEBAR_WIDTH - self.drawer_width()
    }

    /// Distance from the right edge of the window, and width, of the dock.
    pub(in crate::ui) fn dock_frame(&self, window: &Window) -> (f32, f32) {
        dock_frame(self.page_width(window), self.drawer_width())
    }

    /// Space for the entries of a list, inside the page and row padding.
    fn list_width(&self, window: &Window) -> f32 {
        // Page (px_8) and row (px_3) padding on both sides.
        self.page_width(window) - 2. * (2. + 0.75) * f32::from(window.rem_size())
    }

    pub(in crate::ui) fn table_columns(&self, window: &Window) -> TableColumns {
        let chosen: Vec<_> = self
            .preferences
            .columns
            .iter()
            .copied()
            .filter(|column| match self.page {
                // Every track of an album shares these.
                Page::Album(..) => !matches!(
                    column,
                    Column::Artist | Column::Album | Column::Genre | Column::Year
                ),
                // Results mix tracks with collections, so there are no headings.
                Page::Search => *column == Column::Format,
                _ => true,
            })
            .collect();
        TableColumns::new(
            self.list_width(window),
            0.75 * f32::from(window.rem_size()),
            TableContent {
                columns: &chosen,
                curated: matches!(self.page, Page::Queue | Page::Playlist(_)),
                movable: self.can_reorder(),
                artwork: self.row_artwork(),
                selecting: self.selection.choosing,
            },
        )
    }

    pub(in crate::ui) fn collection_columns(&self, window: &Window) -> CollectionColumns {
        CollectionColumns::new(
            self.list_width(window),
            0.75 * f32::from(window.rem_size()),
            self.view_kind().unwrap_or(ViewKind::Albums),
        )
    }

    pub(in crate::ui) fn row_artwork(&self) -> bool {
        self.preferences.show_artwork && self.view().layout != Layout::Compact
    }

    pub(in crate::ui) fn row_height(&self) -> f32 {
        if self.view().layout == Layout::Compact {
            34.
        } else {
            52.
        }
    }

    pub(in crate::ui) fn grid(&self, window: &Window, layout: Layout) -> Grid {
        let rem = f32::from(window.rem_size());
        Grid::new(self.page_width(window) - 3. * rem, 0.5 * rem, layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // The interface toolkit exports a `test` attribute of its own.
    use core::prelude::v1::test;

    const GAP: f32 = 10.5;

    fn title_width(available: f32, content: TableContent) -> f32 {
        let table = TableColumns::new(available, GAP, content);
        let mut used = NUMBER + TIME + table.actions + 3. * GAP;
        if content.artwork {
            used += ARTWORK + GAP;
        }
        if content.selecting {
            used += CHECKBOX + GAP;
        }
        used += table.columns.iter().map(|(_, w)| w + GAP).sum::<f32>();
        available - used
    }

    #[test]
    fn title_stays_readable_at_every_supported_width() {
        // Minimum window with the side panel open, up to an ultrawide display.
        for width in (980..=3440).step_by(20) {
            for drawer in [0., DRAWER_WIDTH] {
                let available = width as f32 - SIDEBAR_WIDTH - drawer - 77.;
                for columns in [&[][..], &Column::DEFAULT, &Column::ALL] {
                    for curated in [false, true] {
                        for selecting in [false, true] {
                            let title = title_width(
                                available,
                                TableContent {
                                    columns,
                                    curated,
                                    movable: curated,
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
    fn grids_fill_the_page_with_tiles_near_their_intended_size() {
        for available in (380..=3200).step_by(10) {
            for (layout, least, most) in [
                (Layout::LargeGrid, 185., 300.),
                (Layout::Grid, 140., 220.),
                (Layout::SmallGrid, 105., 165.),
            ] {
                let grid = Grid::new(available as f32, 7., layout);
                assert!(grid.columns >= 2);
                assert!(
                    (least..=most).contains(&grid.cell),
                    "{layout:?} at {available}: {grid:?}"
                );
            }
        }
    }

    #[test]
    fn collection_lists_drop_columns_before_squeezing_names() {
        let wide = CollectionColumns::new(900., GAP, ViewKind::Albums);
        assert!(wide.artist > 0. && wide.year > 0. && wide.plays > 0. && wide.albums == 0.);
        let narrow = CollectionColumns::new(360., GAP, ViewKind::Albums);
        assert!(narrow.artist == 0. && narrow.plays == 0.);
        assert!(CollectionColumns::new(900., GAP, ViewKind::Artists).albums > 0.);
    }

    #[test]
    fn dock_stays_centred_over_the_page_or_spans_a_narrow_side_panel() {
        // Default window, with and without the side panel.
        assert_eq!(super::dock_frame(964., 0.), (0., 964.));
        assert_eq!(super::dock_frame(644., 320.), (0., 964.));
        // A large window leaves the side panel uncovered.
        assert_eq!(super::dock_frame(1364., 320.), (320. + 62., 1240.));
    }

    #[test]
    fn default_window_shows_all_columns_until_the_panel_opens() {
        let songs = TableContent {
            columns: &Column::DEFAULT,
            curated: false,
            movable: false,
            artwork: true,
            selecting: false,
        };
        let closed = TableColumns::new(1200. - SIDEBAR_WIDTH - 77., GAP, songs);
        assert_eq!(closed.columns.len(), 3);
        let open = TableColumns::new(1200. - SIDEBAR_WIDTH - DRAWER_WIDTH - 77., GAP, songs);
        assert!(open.shows(Column::Format) && !open.shows(Column::Artist));
    }
}
