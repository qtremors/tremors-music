// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Windows system media controls.

use super::{Event, Playback, Track};
use gpui_kit::Window;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use std::{
    sync::mpsc::{self, Receiver},
    time::Duration,
};

/// How far the desktop's skip buttons move, in seconds.
const SEEK_STEP: f64 = 10.;

pub struct Controls {
    controls: MediaControls,
    has_track: bool,
    /// The state and whole second last published.
    published: Option<(bool, bool, u64)>,
}

fn event(event: MediaControlEvent) -> Option<Event> {
    let signed = |direction, seconds: f64| match direction {
        SeekDirection::Forward => seconds,
        SeekDirection::Backward => -seconds,
    };
    Some(match event {
        MediaControlEvent::Play => Event::Play,
        MediaControlEvent::Pause => Event::Pause,
        MediaControlEvent::Toggle => Event::Toggle,
        MediaControlEvent::Next => Event::Next,
        MediaControlEvent::Previous => Event::Previous,
        MediaControlEvent::Stop => Event::Stop,
        MediaControlEvent::Seek(direction) => Event::SeekBy(signed(direction, SEEK_STEP)),
        MediaControlEvent::SeekBy(direction, by) => {
            Event::SeekBy(signed(direction, by.as_secs_f64()))
        }
        MediaControlEvent::SetPosition(position) => Event::SetPosition(position.0.as_secs_f64()),
        MediaControlEvent::SetVolume(volume) => Event::SetVolume(volume),
        MediaControlEvent::Raise => Event::Raise,
        MediaControlEvent::Quit => Event::Quit,
        MediaControlEvent::OpenUri(_) => return None,
    })
}

pub fn open(window: &Window) -> (Option<Controls>, Receiver<Event>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let (tx, rx) = mpsc::channel();
    let hwnd = HasWindowHandle::window_handle(window)
        .ok()
        .and_then(|handle| match handle.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as *mut std::ffi::c_void),
            _ => None,
        });
    let controls = (|| -> Result<_, souvlaki::Error> {
        let mut controls = MediaControls::new(PlatformConfig {
            display_name: "Mixdio",
            dbus_name: "mixdio",
            hwnd,
        })?;
        controls.attach(move |incoming| {
            if let Some(event) = event(incoming) {
                let _ = tx.send(event);
            }
        })?;
        Ok(controls)
    })()
    .map_err(|error| log::warn!("Desktop media controls unavailable: {error:?}"))
    .ok()
    .map(|controls| Controls {
        controls,
        has_track: false,
        published: None,
    });
    (controls, rx)
}

impl Controls {
    pub fn set_track(&mut self, track: Option<Track>) {
        self.has_track = track.is_some();
        self.published = None;
        let track = track.as_ref();
        if let Err(error) = self.controls.set_metadata(MediaMetadata {
            title: track.map(|t| t.title.as_str()),
            artist: track.map(|t| t.artist.as_str()),
            album: track.map(|t| t.album.as_str()),
            cover_url: track.and_then(|t| t.cover.as_deref()),
            duration: track.and_then(|t| Duration::try_from_secs_f64(t.duration).ok()),
        }) {
            log::warn!("Could not update desktop media metadata: {error:?}");
        }
    }

    /// Publish the state if it differs from what the desktop shows. Safe to call often.
    pub fn set_playback(&mut self, playback: Playback) {
        let position = playback.position.max(0.);
        let state = Some((self.has_track, playback.playing, position as u64));
        if self.published == state {
            return;
        }
        self.published = state;
        let progress = Duration::try_from_secs_f64(position)
            .ok()
            .map(MediaPosition);
        if let Err(error) = self.controls.set_playback(if !self.has_track {
            MediaPlayback::Stopped
        } else if playback.playing {
            MediaPlayback::Playing { progress }
        } else {
            MediaPlayback::Paused { progress }
        }) {
            log::warn!("Could not update desktop media playback state: {error:?}");
        }
    }
}
