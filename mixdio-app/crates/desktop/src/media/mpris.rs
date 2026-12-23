// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! The MPRIS D-Bus interface used by Linux desktops, media keys, and `playerctl`.
//!
//! The interface answers from shared state, and its thread sleeps until something the desktop is
//! told about changes. Clients work out the position themselves, so it is only announced when it
//! jumps.

use super::{Event, Playback, Track};
use gpui_kit::Window;
use mixdio_core::settings::RepeatMode;
use std::{
    collections::HashMap,
    ops::BitOr,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, Receiver, Sender},
    },
    time::Instant,
};
use zbus::{
    blocking::connection::Builder,
    object_server::SignalEmitter,
    zvariant::{ObjectPath, Value},
};

const BUS_NAME: &str = "org.mpris.MediaPlayer2.mixdio";
const PATH: &str = "/org/mpris/MediaPlayer2";
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
/// Seconds between the expected and actual position that count as a jump.
const JUMP: f64 = 1.;

/// The parts of the state a change has to announce.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Changes {
    track: bool,
    status: bool,
    repeat: bool,
    shuffle: bool,
    volume: bool,
    speed: bool,
    can_go_next: bool,
    jumped: bool,
}

impl BitOr for Changes {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self {
            track: self.track | other.track,
            status: self.status | other.status,
            repeat: self.repeat | other.repeat,
            shuffle: self.shuffle | other.shuffle,
            volume: self.volume | other.volume,
            speed: self.speed | other.speed,
            can_go_next: self.can_go_next | other.can_go_next,
            jumped: self.jumped | other.jumped,
        }
    }
}

struct State {
    track: Option<Track>,
    playback: Playback,
    /// When `playback` was current.
    since: Instant,
}

impl State {
    fn position(&self, now: Instant) -> f64 {
        let elapsed = if self.playback.playing {
            now.saturating_duration_since(self.since).as_secs_f64() * self.playback.speed
        } else {
            0.
        };
        let end = self.track.as_ref().map_or(0., |track| track.duration);
        (self.playback.position + elapsed).clamp(0., end.max(0.))
    }

    fn set_playback(&mut self, playback: Playback, now: Instant) -> Changes {
        let old = self.playback;
        let jumped = self.track.is_some() && (self.position(now) - playback.position).abs() > JUMP;
        self.playback = playback;
        self.since = now;
        Changes {
            track: false,
            status: old.playing != playback.playing,
            repeat: old.repeat != playback.repeat,
            shuffle: old.shuffle != playback.shuffle,
            volume: old.volume != playback.volume,
            speed: old.speed != playback.speed,
            can_go_next: old.can_go_next != playback.can_go_next,
            jumped,
        }
    }
}

type Shared = Arc<Mutex<State>>;

fn lock(state: &Shared) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Controls {
    state: Shared,
    changes: Sender<Changes>,
}

pub fn open(_: &Window) -> (Option<Controls>, Receiver<Event>) {
    let (events, event_rx) = mpsc::channel();
    let (changes, change_rx) = mpsc::channel();
    let state = Arc::new(Mutex::new(State {
        track: None,
        playback: Playback::default(),
        since: Instant::now(),
    }));
    let shared = state.clone();
    let spawned = std::thread::Builder::new()
        .name("mixdio-media".into())
        .spawn(move || {
            if let Err(error) = serve(&shared, &events, &change_rx) {
                log::info!("Desktop media controls unavailable: {error}");
            }
        });
    let controls = spawned.is_ok().then_some(Controls { state, changes });
    (controls, event_rx)
}

impl Controls {
    pub fn set_track(&mut self, track: Option<Track>) {
        lock(&self.state).track = track;
        self.announce(Changes {
            track: true,
            status: true,
            ..Changes::default()
        });
    }

    /// Record the state, waking the desktop only for what it is told about. Safe to call often.
    pub fn set_playback(&mut self, playback: Playback) {
        let changes = lock(&self.state).set_playback(playback, Instant::now());
        if changes != Changes::default() {
            self.announce(changes);
        }
    }

    fn announce(&self, changes: Changes) {
        // Without a session bus nothing listens, which is not an error.
        let _ = self.changes.send(changes);
    }
}

fn serve(state: &Shared, events: &Sender<Event>, changes: &Receiver<Changes>) -> zbus::Result<()> {
    let connect = |name: &str| {
        Builder::session()?
            .serve_at(
                PATH,
                Root {
                    events: events.clone(),
                },
            )?
            .serve_at(
                PATH,
                Player {
                    state: state.clone(),
                    events: events.clone(),
                },
            )?
            .name(name)?
            .build()
    };
    let connection = match connect(BUS_NAME) {
        Err(zbus::Error::NameTaken) => {
            connect(&format!("{BUS_NAME}.instance{}", std::process::id()))?
        }
        other => other?,
    };
    let player = connection.object_server().interface::<_, Player>(PATH)?;
    while let Ok(first) = changes.recv() {
        let change = changes.try_iter().fold(first, BitOr::bitor);
        zbus::block_on(player.get().announce(change, player.signal_emitter()))?;
    }
    Ok(())
}

struct Root {
    events: Sender<Event>,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        let _ = self.events.send(Event::Raise);
    }

    fn quit(&self) {
        let _ = self.events.send(Event::Quit);
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn identity(&self) -> &str {
        "Mixdio"
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        "mixdio"
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

struct Player {
    state: Shared,
    events: Sender<Event>,
}

/// D-Bus carries times as whole microseconds.
fn micros(seconds: f64) -> i64 {
    (seconds * 1_000_000.) as i64
}

fn seconds(micros: i64) -> f64 {
    micros as f64 / 1_000_000.
}

fn track_path(track: Option<&Track>) -> String {
    track.map_or_else(
        || NO_TRACK.into(),
        |track| {
            format!(
                "/io/github/qtremors/mixdio/track/{}",
                track.id.unsigned_abs()
            )
        },
    )
}

fn metadata(track: Option<&Track>) -> HashMap<String, Value<'static>> {
    let mut fields = HashMap::new();
    if let Ok(path) = ObjectPath::try_from(track_path(track)) {
        fields.insert("mpris:trackid".into(), Value::from(path));
    }
    let Some(track) = track else {
        return fields;
    };
    fields.insert("mpris:length".into(), micros(track.duration).into());
    let mut text = |name: &str, value: &str, list: bool| {
        if !value.is_empty() {
            let value = if list {
                Value::from(vec![value.to_owned()])
            } else {
                Value::from(value.to_owned())
            };
            fields.insert(name.into(), value);
        }
    };
    text("xesam:title", &track.title, false);
    text("xesam:artist", &track.artist, true);
    text("xesam:album", &track.album, false);
    text("xesam:albumArtist", &track.album_artist, true);
    text("xesam:genre", &track.genre, true);
    text(
        "mpris:artUrl",
        track.cover.as_deref().unwrap_or_default(),
        false,
    );
    if let Some(number) = track.number.and_then(|number| i32::try_from(number).ok()) {
        fields.insert("xesam:trackNumber".into(), number.into());
    }
    fields
}

impl Player {
    fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }

    async fn announce(&self, change: Changes, emitter: &SignalEmitter<'_>) -> zbus::Result<()> {
        if change.track {
            self.metadata_changed(emitter).await?;
        }
        if change.status {
            self.playback_status_changed(emitter).await?;
        }
        if change.repeat {
            self.loop_status_changed(emitter).await?;
        }
        if change.shuffle {
            self.shuffle_changed(emitter).await?;
        }
        if change.volume {
            self.volume_changed(emitter).await?;
        }
        if change.speed {
            self.rate_changed(emitter).await?;
        }
        if change.can_go_next {
            self.can_go_next_changed(emitter).await?;
        }
        if change.jumped {
            Self::seeked(emitter, self.position()).await?;
        }
        Ok(())
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn play(&self) {
        self.send(Event::Play);
    }

    fn pause(&self) {
        self.send(Event::Pause);
    }

    fn play_pause(&self) {
        self.send(Event::Toggle);
    }

    fn stop(&self) {
        self.send(Event::Stop);
    }

    fn next(&self) {
        self.send(Event::Next);
    }

    fn previous(&self) {
        self.send(Event::Previous);
    }

    fn seek(&self, offset: i64) {
        self.send(Event::SeekBy(seconds(offset)));
    }

    /// Requests for another track, or for a position outside this one, are out of date.
    fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
        let position = seconds(position);
        let valid = {
            let state = lock(&self.state);
            state.track.as_ref().is_some_and(|track| {
                track_id.as_str() == track_path(Some(track))
                    && (0. ..=track.duration).contains(&position)
            })
        };
        if valid {
            self.send(Event::SetPosition(position));
        }
    }

    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        let state = lock(&self.state);
        match (&state.track, state.playback.playing) {
            (None, _) => "Stopped",
            (Some(_), true) => "Playing",
            (Some(_), false) => "Paused",
        }
    }

    #[zbus(property)]
    fn loop_status(&self) -> &str {
        match lock(&self.state).playback.repeat {
            RepeatMode::Off => "None",
            RepeatMode::All => "Playlist",
            RepeatMode::One => "Track",
        }
    }

    // Setters record the value at once, because it is announced as soon as they return.
    #[zbus(property)]
    fn set_loop_status(&self, status: String) {
        let repeat = match status.as_str() {
            "None" => RepeatMode::Off,
            "Playlist" => RepeatMode::All,
            "Track" => RepeatMode::One,
            _ => return,
        };
        lock(&self.state).playback.repeat = repeat;
        self.send(Event::SetRepeat(repeat));
    }

    #[zbus(property)]
    fn shuffle(&self) -> bool {
        lock(&self.state).playback.shuffle
    }

    #[zbus(property)]
    fn set_shuffle(&self, shuffle: bool) {
        lock(&self.state).playback.shuffle = shuffle;
        self.send(Event::SetShuffle(shuffle));
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        lock(&self.state).playback.speed
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        self.rate().min(1.)
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        self.rate().max(1.)
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, Value<'static>> {
        metadata(lock(&self.state).track.as_ref())
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        lock(&self.state).playback.volume
    }

    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        if volume.is_finite() {
            let volume = volume.clamp(0., 1.);
            lock(&self.state).playback.volume = volume;
            self.send(Event::SetVolume(volume));
        }
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        micros(lock(&self.state).position(Instant::now()))
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        lock(&self.state).playback.can_go_next
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_control(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Changes, NO_TRACK, State, metadata, track_path};
    use crate::media::{Playback, Track};
    use std::time::{Duration, Instant};

    fn playing(position: f64) -> Playback {
        Playback {
            playing: true,
            position,
            speed: 2.,
            volume: 1.,
            ..Playback::default()
        }
    }

    fn state(now: Instant) -> State {
        State {
            track: Some(Track {
                id: 7,
                title: "Night Drive".into(),
                duration: 100.,
                ..Track::default()
            }),
            playback: playing(10.),
            since: now,
        }
    }

    #[test]
    fn position_advances_with_speed_and_stops_at_the_end() {
        let now = Instant::now();
        let mut state = state(now);
        assert_eq!(state.position(now + Duration::from_secs(5)), 20.);
        assert_eq!(state.position(now + Duration::from_secs(500)), 100.);
        state.playback.playing = false;
        assert_eq!(state.position(now + Duration::from_secs(5)), 10.);
    }

    #[test]
    fn steady_playback_announces_nothing_and_jumps_are_noticed() {
        let now = Instant::now();
        let mut state = state(now);
        let later = now + Duration::from_secs(5);
        assert_eq!(state.set_playback(playing(20.3), later), Changes::default());
        assert!(state.set_playback(playing(60.), later).jumped);
        let paused = Playback {
            playing: false,
            ..playing(60.)
        };
        assert_eq!(
            state.set_playback(paused, later),
            Changes {
                status: true,
                ..Changes::default()
            }
        );
    }

    #[test]
    fn metadata_leaves_out_what_is_unknown() {
        let state = state(Instant::now());
        let fields = metadata(state.track.as_ref());
        assert!(fields.contains_key("xesam:title") && fields.contains_key("mpris:trackid"));
        assert!(!fields.contains_key("xesam:album") && !fields.contains_key("mpris:artUrl"));
        assert_eq!(metadata(None).len(), 1);
        assert_eq!(track_path(None), NO_TRACK);
    }
}
