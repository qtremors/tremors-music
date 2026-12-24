// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Where the window was, for the next start. Kept in a small file of its own because the window
//! opens before the library does.

use super::*;
use std::path::Path;

const FILE: &str = "window.txt";
const MINI_FILE: &str = "mini-window.txt";
const DEFAULT: (f32, f32) = (1200., 800.);
pub(super) const MINIMUM: (f32, f32) = (980., 640.);
/// Enough of the title bar to grab the window with.
const REACHABLE: f32 = 120.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Placement {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    maximized: bool,
}

impl Placement {
    /// Fullscreen belongs to a listening session and is not remembered.
    pub fn of(bounds: WindowBounds) -> Option<Self> {
        let (bounds, maximized) = match bounds {
            WindowBounds::Windowed(bounds) => (bounds, false),
            WindowBounds::Maximized(bounds) => (bounds, true),
            WindowBounds::Fullscreen(_) => return None,
        };
        Some(Self {
            x: bounds.origin.x.into(),
            y: bounds.origin.y.into(),
            width: bounds.size.width.into(),
            height: bounds.size.height.into(),
            maximized,
        })
    }

    fn parse(text: &str) -> Option<Self> {
        let values: Vec<f32> = text
            .split_whitespace()
            .map(|value| value.parse().ok().filter(|value: &f32| value.is_finite()))
            .collect::<Option<_>>()?;
        let [x, y, width, height, maximized] = values[..] else {
            return None;
        };
        Some(Self {
            x,
            y,
            width: width.max(MINIMUM.0),
            height: height.max(MINIMUM.1),
            maximized: maximized != 0.,
        })
    }

    /// Whether the window can be seen and moved on one of these screens.
    fn reachable(&self, screens: &[(f32, f32, f32, f32)]) -> bool {
        screens.iter().any(|(x, y, width, height)| {
            self.x + self.width >= x + REACHABLE
                && self.x <= x + width - REACHABLE
                && self.y >= y - 8.
                && self.y <= y + height - REACHABLE
        })
    }

    pub fn save(&self, folder: &Path) -> std::io::Result<()> {
        self.save_as(&folder.join(FILE))
    }

    /// Remember the place of the mini player. Its size never changes.
    pub fn save_mini(&self, folder: &Path) -> std::io::Result<()> {
        self.save_as(&folder.join(MINI_FILE))
    }

    fn save_as(&self, file: &Path) -> std::io::Result<()> {
        let text = format!(
            "{} {} {} {} {}",
            self.x,
            self.y,
            self.width,
            self.height,
            u8::from(self.maximized)
        );
        std::fs::write(file, text)
    }
}

/// What lets a desktop tell that windows belong to this app, and draw its icon on them. Windows
/// takes both from the program itself.
pub(super) fn identity() -> WindowOptions {
    #[cfg(not(windows))]
    let icon = image::load_from_memory(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../assets/Mixdio-128.png"
    )))
    .ok()
    .map(|icon| Arc::new(icon.into_rgba8()));
    #[cfg(windows)]
    let icon = None;
    WindowOptions {
        app_id: Some("mixdio".into()),
        icon,
        ..Default::default()
    }
}

/// A placement saved earlier, if a screen still shows it.
fn saved(file: &Path, cx: &App) -> Option<Placement> {
    let screens: Vec<_> = cx
        .displays()
        .iter()
        .map(|display| {
            let bounds = display.bounds();
            (
                bounds.origin.x.into(),
                bounds.origin.y.into(),
                bounds.size.width.into(),
                bounds.size.height.into(),
            )
        })
        .collect();
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| Placement::parse(&text))
        .filter(|placement| !cfg!(windows) || placement.reachable(&screens))
}

/// Where the mini player was, or the bottom right corner of the main screen.
pub(super) fn mini_bounds(
    folder: &Path,
    size: Size<Pixels>,
    margin: Pixels,
    cx: &App,
) -> Bounds<Pixels> {
    let saved = cfg!(windows)
        .then(|| saved(&folder.join(MINI_FILE), cx))
        .flatten();
    let origin = match (saved, cx.primary_display()) {
        (Some(saved), _) => point(px(saved.x), px(saved.y)),
        (None, Some(display)) => {
            let corner = display.visible_bounds().bottom_right();
            point(
                corner.x - size.width - margin,
                corner.y - size.height - margin,
            )
        }
        (None, None) => Default::default(),
    };
    Bounds::new(origin, size)
}

/// The last placement if a screen still shows it, otherwise the middle of the main screen.
pub(super) fn initial_bounds(folder: &Path, cx: &App) -> WindowBounds {
    let saved = saved(&folder.join(FILE), cx);
    let Some(saved) = saved else {
        let size = size(px(DEFAULT.0), px(DEFAULT.1));
        return WindowBounds::Windowed(Bounds::centered(None, size, cx));
    };
    let size = size(px(saved.width), px(saved.height));
    let bounds = if cfg!(windows) {
        Bounds::new(point(px(saved.x), px(saved.y)), size)
    } else {
        // Wayland does not tell positions, and X11 window managers shift them by their frame.
        Bounds::centered(None, size, cx)
    };
    if saved.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // The interface toolkit exports a `test` attribute of its own.
    use core::prelude::v1::test;

    const SCREEN: (f32, f32, f32, f32) = (0., 0., 1920., 1080.);

    #[test]
    fn a_placement_survives_saving() {
        let folder = std::env::temp_dir().join(format!("mixdio-window-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let placement = Placement {
            x: -12.5,
            y: 40.,
            width: 1400.,
            height: 900.,
            maximized: true,
        };
        placement.save(&folder).unwrap();
        let text = std::fs::read_to_string(folder.join(FILE)).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(Placement::parse(&text), Some(placement));
    }

    #[test]
    fn damaged_and_unreachable_placements_are_ignored() {
        for text in ["", "1 2 3", "a b c d e", "NaN 0 1200 800 0", "1 2 3 4 5 6"] {
            assert_eq!(Placement::parse(text), None, "{text:?}");
        }
        let at = |x, y| Placement::parse(&format!("{x} {y} 1200 800 0")).unwrap();
        assert!(at(100, 100).reachable(&[SCREEN]));
        // A second screen that is no longer connected.
        assert!(!at(2500, 100).reachable(&[SCREEN]));
        assert!(!at(100, -500).reachable(&[SCREEN]));
        assert!(!at(100, 100).reachable(&[]));
        assert_eq!(Placement::parse("0 0 10 10 0").unwrap().width, MINIMUM.0);
    }
}
