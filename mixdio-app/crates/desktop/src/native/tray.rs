// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! The icon in the notification area. It has a hidden window and a thread of its own, so its menu
//! keeps working while the app is busy.

use crate::media::Event;
use std::{
    cell::RefCell,
    io,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, Receiver, Sender},
    },
    thread::JoinHandle,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Shell::{
            NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
            NIM_SETVERSION, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
        },
        WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
            DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, HICON,
            IMAGE_ICON, LR_SHARED, LoadImageW, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG,
            PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON,
            SM_CYSMICON, SetForegroundWindow, SetMenuDefaultItem, TPM_BOTTOMALIGN, TPM_NONOTIFY,
            TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE,
            WM_CONTEXTMENU, WM_DESTROY, WM_NULL, WNDCLASSW, WS_OVERLAPPED,
        },
    },
};

/// Sent by the icon when it is used.
const ICON: u32 = WM_APP + 1;
/// Sent by the app when the icon should look different.
const REFRESH: u32 = WM_APP + 2;
/// The icon was used with the keyboard. Windows defines this next to `NIN_SELECT`.
const NIN_KEYSELECT: u32 = NIN_SELECT + 1;

#[derive(Clone, Debug, Default, PartialEq)]
struct Shown {
    /// What plays, or nothing.
    track: Option<String>,
    playing: bool,
}

pub struct Tray {
    window: isize,
    shown: Arc<Mutex<Shown>>,
    events: Receiver<Event>,
    thread: Option<JoinHandle<()>>,
}

struct Worker {
    window: HWND,
    shown: Arc<Mutex<Shown>>,
    events: Sender<Event>,
    /// Sent to every window after Explorer restarts, which forgets all icons.
    taskbar_created: u32,
}

thread_local! {
    static WORKER: RefCell<Option<Worker>> = const { RefCell::new(None) };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn lock(shown: &Mutex<Shown>) -> MutexGuard<'_, Shown> {
    shown.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Menu entries, numbered from one. Zero means that nothing was chosen.
const ENTRIES: [(&str, Event); 6] = [
    ("Show Mixdio", Event::Raise),
    ("Mini player", Event::Mini),
    ("Play", Event::Toggle),
    ("Next track", Event::Next),
    ("Previous track", Event::Previous),
    ("Quit", Event::Quit),
];
/// Entries that start a new group.
const GROUPS: [usize; 2] = [2, 5];

impl Tray {
    pub fn new() -> io::Result<Self> {
        let shown = Arc::new(Mutex::new(Shown::default()));
        let (events_tx, events) = mpsc::channel();
        let (ready_tx, ready) = mpsc::channel();
        let worker_shown = Arc::clone(&shown);
        let thread = std::thread::Builder::new()
            .name("tray".into())
            .spawn(move || run(worker_shown, events_tx, &ready_tx))?;
        let window = ready
            .recv()
            .unwrap_or_else(|_| Err(io::Error::other("The icon stopped before it was ready")))?;
        Ok(Self {
            window,
            shown,
            events,
            thread: Some(thread),
        })
    }

    pub fn event(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    /// Show what plays. Safe to call often.
    pub fn set(&self, track: Option<&str>, playing: bool) {
        let mut shown = lock(&self.shown);
        if shown.playing == playing && shown.track.as_deref() == track {
            return;
        }
        *shown = Shown {
            track: track.map(str::to_owned),
            playing,
        };
        drop(shown);
        // SAFETY: posting to a window that is gone fails without harm.
        unsafe { PostMessageW(self.window as HWND, REFRESH, 0, 0) };
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { PostMessageW(self.window as HWND, WM_CLOSE, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(shown: Arc<Mutex<Shown>>, events: Sender<Event>, ready: &Sender<io::Result<isize>>) {
    let class = wide("MixdioTray");
    // SAFETY: names end with a zero and outlive the calls, and the window belongs to this thread.
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        // Registering again fails when the icon was shown before, and the old class still works.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        });
        let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Mixdio").as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        );
        if window.is_null() {
            let _ = ready.send(Err(io::Error::last_os_error()));
            return;
        }
        let worker = Worker {
            window,
            shown,
            events,
            taskbar_created,
        };
        let added = worker.add();
        WORKER.set(Some(worker));
        if !added {
            // Explorer may not run yet. The icon follows when it announces itself.
            log::warn!("The notification area is not ready yet");
        }
        let _ = ready.send(Ok(window as isize));
        let mut message = MSG::default();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    WORKER.set(None);
}

/// Text next to the pointer. Windows shows at most 127 characters.
fn tip(shown: &Shown) -> [u16; 128] {
    let text = match &shown.track {
        Some(track) => track.as_str(),
        None => "Mixdio",
    };
    let mut tip = [0; 128];
    let mut length = 0;
    for ch in text.chars() {
        if length + ch.len_utf16() > tip.len() - 1 {
            break;
        }
        length += ch.encode_utf16(&mut tip[length..]).len();
    }
    tip
}

impl Worker {
    fn data(&self) -> NOTIFYICONDATAW {
        // SAFETY: the icon is the first resource of this program, and Windows keeps shared ones.
        let icon = unsafe {
            LoadImageW(
                GetModuleHandleW(std::ptr::null()),
                std::ptr::without_provenance(1),
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_SHARED,
            )
        } as HICON;
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: ICON,
            hIcon: icon,
            szTip: tip(&lock(&self.shown)),
            ..Default::default()
        }
    }

    fn add(&self) -> bool {
        let mut data = self.data();
        // SAFETY: `data` describes itself and outlives the calls.
        unsafe {
            let added = Shell_NotifyIconW(NIM_ADD, &data) != 0;
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &data);
            added
        }
    }

    fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }
}

/// Ask what to do. The menu runs its own message loop, so nothing may be borrowed meanwhile.
fn choose(window: HWND, shown: &Shown) -> Option<Event> {
    // SAFETY: text outlives the calls that copy it, and the menu is destroyed before returning.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        if let Some(track) = &shown.track {
            // An ampersand would underline the next letter.
            let track: String = track.chars().take(60).collect();
            let track = wide(&track.replace('&', "&&"));
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, track.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        }
        for (index, (label, event)) in ENTRIES.iter().enumerate() {
            if GROUPS.contains(&index) {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            }
            let label = if *event == Event::Toggle && shown.playing {
                "Pause"
            } else {
                label
            };
            AppendMenuW(menu, MF_STRING, index + 1, wide(label).as_ptr());
        }
        SetMenuDefaultItem(menu, 1, 0);
        let mut pointer = POINT::default();
        GetCursorPos(&mut pointer);
        // Without this the menu stays open when something else is clicked.
        SetForegroundWindow(window);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
            pointer.x,
            pointer.y,
            0,
            window,
            std::ptr::null(),
        );
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        let index = usize::try_from(chosen).ok()?.checked_sub(1)?;
        ENTRIES.get(index).map(|(_, event)| event.clone())
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let with = |act: &dyn Fn(&Worker)| WORKER.with_borrow(|worker| worker.as_ref().map(act));
    match message {
        ICON => match lparam as u32 & 0xffff {
            NIN_SELECT | NIN_KEYSELECT => {
                with(&|worker| worker.send(Event::Raise));
            }
            WM_CONTEXTMENU => {
                let shown = WORKER.with_borrow(|worker| {
                    worker.as_ref().map(|worker| lock(&worker.shown).clone())
                });
                if let Some(event) = shown.and_then(|shown| choose(window, &shown)) {
                    with(&|worker| worker.send(event.clone()));
                }
            }
            _ => {}
        },
        REFRESH => {
            with(&|worker| {
                // SAFETY: the data describes itself and outlives the call.
                unsafe { Shell_NotifyIconW(NIM_MODIFY, &worker.data()) };
            });
        }
        // SAFETY: this is the window's own thread.
        WM_CLOSE => unsafe {
            DestroyWindow(window);
        },
        WM_DESTROY => {
            with(&|worker| {
                // SAFETY: as above.
                unsafe { Shell_NotifyIconW(NIM_DELETE, &worker.data()) };
            });
            // SAFETY: ends the loop of this thread only.
            unsafe { PostQuitMessage(0) };
        }
        _ => {
            let returned = WORKER.with_borrow(|worker| {
                worker
                    .as_ref()
                    .is_some_and(|worker| message == worker.taskbar_created)
            });
            if returned {
                with(&|worker| {
                    worker.add();
                });
            } else {
                // SAFETY: passes on exactly what Windows sent.
                return unsafe { DefWindowProcW(window, message, wparam, lparam) };
            }
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(tip: [u16; 128]) -> String {
        let end = tip.iter().position(|unit| *unit == 0).unwrap();
        String::from_utf16(&tip[..end]).unwrap()
    }

    #[test]
    fn long_titles_end_at_a_whole_character() {
        let shown = |track: Option<String>| Shown {
            track,
            playing: true,
        };
        assert_eq!(text(tip(&shown(None))), "Mixdio");
        assert_eq!(text(tip(&shown(Some("Jóga".into())))), "Jóga");
        let long = text(tip(&shown(Some(format!("a{}", "🎵".repeat(100))))));
        assert_eq!(long, format!("a{}", "🎵".repeat(63)));
    }

    #[test]
    fn the_icon_comes_and_goes() {
        for _ in 0..2 {
            let tray = Tray::new().unwrap();
            tray.set(Some("Song"), true);
            assert!(tray.event().is_none());
        }
    }
}
