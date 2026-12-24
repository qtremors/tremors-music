// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, SW_HIDE, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow,
    },
};

pub fn handle(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}

/// Take a window off the screen and the taskbar. It keeps running.
pub fn hide(window: &Window) {
    if let Some(handle) = handle(window) {
        // SAFETY: the handle belongs to a window that is open for as long as it is borrowed.
        unsafe { ShowWindow(handle, SW_HIDE) };
    }
}

pub fn show(window: &Window) {
    if let Some(handle) = handle(window) {
        // SAFETY: as above.
        unsafe {
            ShowWindow(handle, SW_SHOW);
            if IsIconic(handle) != 0 {
                ShowWindow(handle, SW_RESTORE);
            }
        }
    }
    window.activate_window();
}

pub fn keep_on_top(window: &Window, on: bool) {
    if let Some(handle) = handle(window) {
        let order = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: as above.
        unsafe { SetWindowPos(handle, order, 0, 0, 0, 0, flags) };
    }
}
