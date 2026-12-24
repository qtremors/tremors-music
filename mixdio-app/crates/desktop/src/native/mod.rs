// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! What the interface toolkit has no words for: hiding windows, keeping one on top, and the icon
//! in the notification area.

#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod window;

#[cfg(windows)]
pub use tray::Tray;
#[cfg(windows)]
pub use window::{handle, hide, keep_on_top, show};

#[cfg(not(windows))]
use gpui_kit::Window;

/// Other desktops cannot take a window off the screen and bring it back.
#[cfg(not(windows))]
pub fn hide(window: &Window) {
    window.minimize_window();
}

#[cfg(not(windows))]
pub fn show(window: &Window) {
    window.activate_window();
}
