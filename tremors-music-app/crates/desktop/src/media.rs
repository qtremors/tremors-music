// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use gpui_kit::Window;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
};
use std::{
    sync::mpsc::{self, Receiver},
    time::Duration,
};
use tremors_core::model::Song;

#[cfg(target_os = "linux")]
fn linux_session_bus_available() -> bool {
    if let Ok(addr) = std::env::var("DBUS_SESSION_BUS_ADDRESS")
        && !addr.trim().is_empty()
    {
        return true;
    }
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(|dir| std::path::PathBuf::from(dir).join("bus"))
        .is_some_and(|socket| socket.as_os_str().len() < 104 && std::fs::metadata(&socket).is_ok())
}

pub fn open(window: &Window) -> (Option<MediaControls>, Receiver<MediaControlEvent>) {
    let (tx, rx) = mpsc::channel();
    #[cfg(target_os = "linux")]
    if !linux_session_bus_available() {
        log::info!("Desktop media controls skipped: no D-Bus session bus available");
        return (None, rx);
    }
    #[cfg(windows)]
    let hwnd = {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        HasWindowHandle::window_handle(window)
            .ok()
            .and_then(|handle| match handle.as_raw() {
                RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as *mut std::ffi::c_void),
                _ => None,
            })
    };
    #[cfg(not(windows))]
    let hwnd = {
        let _ = window;
        None
    };
    let controls = (|| -> Result<_, souvlaki::Error> {
        let mut controls = MediaControls::new(PlatformConfig {
            display_name: "Tremors Music",
            dbus_name: "tremorsmusic",
            hwnd,
        })?;
        controls.attach(move |event| {
            let _ = tx.send(event);
        })?;
        Ok(controls)
    })()
    .map_err(|error| log::warn!("Desktop media controls unavailable: {error:?}"))
    .ok();
    (controls, rx)
}

/// Only fields published to the operating system participate in refresh decisions.
pub fn revision(song: &Song) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (
        song.id,
        &song.title,
        &song.artist,
        &song.album,
        &song.cover,
        song.duration.to_bits(),
    )
        .hash(&mut hash);
    hash.finish()
}

fn cover_url(path: &std::path::Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    #[cfg(windows)]
    {
        // souvlaki's Windows SMTC backend strips "file://" and passes the remainder verbatim to
        // WinRT StorageFile::GetFileFromPathAsync, which rejects RFC 8089 "/C:/..." and "%20".
        let raw = path.to_str()?;
        let native = raw.strip_prefix(r"\\?\").unwrap_or(raw);
        Some(format!("file://{native}"))
    }
    #[cfg(not(windows))]
    {
        url::Url::from_file_path(path).ok().map(String::from)
    }
}

pub fn metadata(controls: &mut MediaControls, song: Option<&Song>) {
    let cover = song.and_then(|s| s.cover.as_deref()).and_then(cover_url);
    if let Err(error) = controls.set_metadata(MediaMetadata {
        title: song.map(|s| s.title.as_str()),
        artist: song.map(|s| s.artist.as_str()),
        album: song.map(|s| s.album.as_str()),
        cover_url: cover.as_deref(),
        duration: song.and_then(|s| Duration::try_from_secs_f64(s.duration.max(0.)).ok()),
    }) {
        log::warn!("Could not update desktop media metadata: {error:?}");
    }
}

pub fn playback(controls: &mut MediaControls, has_track: bool, playing: bool, position: f64) {
    let progress = Duration::try_from_secs_f64(position.max(0.))
        .ok()
        .map(MediaPosition);
    if let Err(error) = controls.set_playback(if !has_track {
        MediaPlayback::Stopped
    } else if playing {
        MediaPlayback::Playing { progress }
    } else {
        MediaPlayback::Paused { progress }
    }) {
        log::warn!("Could not update desktop media playback state: {error:?}");
    }
}
