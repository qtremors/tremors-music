// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Desktop state and entry point, with worker, playback, browsing, and view modules.

mod actions;
mod assets;
mod audio_settings;
mod backup;
mod batch;
mod browsing;
mod columns;
mod covers;
mod dialogs;
mod file_tasks;
mod inputs;
mod listening;
mod lyric_editor;
mod metadata;
mod mini;
mod motion;
mod navigation;
mod opening;
mod panels;
mod playback;
mod queue_tools;
mod runtime;
mod scrolling;
mod selection;
mod theme;
mod timer;
mod undo;
mod views;
mod window_state;

use actions::{Act, Drag, Place, Target};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Disableable, FocusTrapElement, Icon, Selectable, Sizable, Theme, ThemeMode,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem},
    scroll::{ScrollableElement, Scrollbar},
    slider::{Slider, SliderEvent, SliderState, SliderValue},
    switch::Switch,
};
use gpui_kit::{prelude::*, *};
use mixdio_core::{
    browsing::{
        BrowsePage as Page, BrowseRow as Row, add_headings, artist_albums, build_rows, song_index,
        visible_songs,
    },
    lyrics::{active_line, parse_lrc},
    model::{Snapshot, Song, count_label, duration_label, total_label},
    playback::{self as audio, AudioCommand, AudioEvent, AudioHandle},
    queue::Queue,
    service::{self, LibraryCommand, LibraryEvent, LibraryHandle},
    settings::{AppPaths, Preferences, RepeatMode},
    views::{Column, Layout, PageView, SortKey, ViewKind},
};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering, mpsc},
    time::{Duration, Instant},
};

actions!(
    mixdio,
    [
        TogglePlayback,
        NextTrack,
        PreviousTrack,
        FocusSearch,
        FilterPage,
        MoveUp,
        MoveDown,
        MoveLeft,
        MoveRight,
        ExtendUp,
        ExtendDown,
        SelectAll,
        ToggleShuffle,
        CycleRepeat,
        FavoriteCurrent,
        NewPlaylist,
        OpenSettings,
        Forward,
        VolumeUp,
        VolumeDown,
        Mute,
        SeekForward,
        SeekBackward,
        ShowQueue,
        ShowLyrics,
        Fullscreen,
        MiniPlayerMode,
        Back,
        Escape,
        PageUp,
        PageDown,
        ScrollTop,
        ScrollBottom,
        ActivateCollection,
        ShowShortcuts,
        Undo
    ]
);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SettingsTab {
    #[default]
    AudioOutput,
    DspEq,
    Playback,
    Library,
    Appearance,
    Backup,
}

impl SettingsTab {
    const ALL: [Self; 6] = [
        Self::AudioOutput,
        Self::DspEq,
        Self::Playback,
        Self::Library,
        Self::Appearance,
        Self::Backup,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::AudioOutput => "Audio Output",
            Self::DspEq => "DSP & EQ",
            Self::Playback => "Playback",
            Self::Library => "Library",
            Self::Appearance => "Appearance",
            Self::Backup => "Backup",
        }
    }
}

#[derive(Clone)]
enum Overlay {
    RestoreBackup,
    SleepTimer,
    SignalPath,
    /// Create a smart mix, or edit the one with this id.
    SmartMix(Option<String>),
    SaveQueue,
    ClearListening,
    Shortcuts,
    CloseUnsaved,
    DiscardEdits(Page, bool),
    CreatePlaylist,
    RenamePlaylist(i64),
    AddToPlaylist(Vec<i64>),
    DeletePlaylist(i64),
    RemoveFolder(PathBuf),
    Reset(bool),
    Details(Box<Song>),
    RelocateFolder(PathBuf),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::ui) enum RightDrawer {
    Queue,
    Lyrics,
}

struct MusicApp {
    panels: panels::Panels,
    cells: panels::Cells,
    backup_review: Option<backup::BackupReview>,
    selection: selection::Selection,
    metadata: Option<metadata::MetadataEditor>,
    batch_editor: Option<batch::Editor>,
    lyric_editor: Option<lyric_editor::Editor>,
    file_tx: mpsc::Sender<(file_tasks::FileTask, Option<PathBuf>)>,
    file_rx: mpsc::Receiver<(file_tasks::FileTask, Option<PathBuf>)>,
    picking_file: bool,
    minimum_duration: Entity<InputState>,
    sleep_timer: Option<mixdio_core::sleep_timer::SleepTimer>,
    timer_finish_track: bool,
    timer_fade: bool,
    timer_label: String,
    timer_gain: f32,
    page_revision: usize,
    paths: AppPaths,
    library: LibraryHandle,
    audio: AudioHandle,
    signal_path: Option<audio::SignalPath>,
    #[cfg(any(windows, target_os = "linux"))]
    output_devices: Vec<audio::output::OutputDeviceInfo>,
    settings_tab: SettingsTab,
    rg_progress: Option<(usize, usize, String)>,
    folder_rx: mpsc::Receiver<Option<PathBuf>>,
    folder_tx: mpsc::Sender<Option<PathBuf>>,
    picking_folder: bool,
    tracker: mixdio_core::listening::Tracker,
    listening_period: mixdio_core::listening::Period,
    listening_report: Option<Arc<mixdio_core::listening::Report>>,
    checkup: Option<Vec<mixdio_core::checkup::Finding>>,
    undo: Option<undo::Undo>,
    snapshot: Arc<Snapshot>,
    snapshot_revision: u64,
    initialized: bool,
    preferences: Preferences,
    loaded: bool,
    page: Page,
    rows: Vec<Row>,
    row_summary: browsing::RowSummary,
    artist_collections: Vec<Row>,
    show_artist_albums: bool,
    gallery_columns: usize,
    page_scroll: ScrollHandle,
    saved_scroll: Vec<(Page, scrolling::PageScroll)>,
    home_scroll: std::collections::HashMap<&'static str, ScrollHandle>,
    overlay_focus: FocusHandle,
    overlay_return_focus: Option<FocusHandle>,
    overlay_scroll: ScrollHandle,
    table_scroll: UniformListScrollHandle,
    gallery_scroll: UniformListScrollHandle,
    query: String,
    search: Entity<InputState>,
    /// Narrows the current page without leaving it.
    filter: String,
    filter_input: Entity<InputState>,
    filter_open: bool,
    playlist_name: Entity<InputState>,
    smart_name: Entity<InputState>,
    smart_query: Entity<InputState>,
    folder_path: Entity<InputState>,
    relocate_path: Entity<InputState>,
    seek: Entity<SliderState>,
    volume: Entity<SliderState>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
    queue: Queue,
    generation: u64,
    prepared_next: Option<audio::NextTrack>,
    audio_edit_pending: bool,
    next_token: u64,
    sound: audio_settings::Controls,
    is_playing: bool,
    loading: bool,
    ended: bool,
    position: f64,
    duration: f64,
    seeking: bool,
    scanning: bool,
    status: String,
    status_seen: (String, Instant),
    status_error: Option<String>,
    /// The library could not be opened, so nothing in it can be shown or saved.
    library_failed: bool,
    warnings: Vec<String>,
    metadata_error: Option<String>,
    lyric_error: Option<String>,
    overlay: Option<Overlay>,
    history: Vec<Page>,
    /// Pages left with Back.
    future: Vec<Page>,
    window_title: String,
    placement: Option<window_state::Placement>,
    saved_at: Instant,
    /// Playback position shown by the last repaint it caused.
    painted_position: f64,
    /// When unsaved preference changes began, such as while a volume key repeats.
    preferences_changed: Option<Instant>,
    /// Files on their way from outside the library to the queue.
    opening: opening::Opening,
    main_window: AnyWindowHandle,
    mini: Option<mini::Open>,
    mini_placement: Option<window_state::Placement>,
    /// Whether the window is out of sight, so its artwork is not kept in memory.
    resting: bool,
    /// The icon in the notification area, while closing the window keeps the music playing.
    #[cfg(windows)]
    tray: Option<crate::native::Tray>,
    muted: bool,
    immersive: bool,
    right_drawer: Option<RightDrawer>,
    drawer_scroll: ScrollHandle,
    /// Lyric line last followed by the side panel.
    drawer_line: Option<usize>,
    drawer_queue_scroll: UniformListScrollHandle,
    drawer_position: Option<usize>,
    /// Artwork accents as raw HSL. `None` while pending or when a cover has no clear colour.
    cover_palette_cache: std::collections::HashMap<PathBuf, Option<(f32, f32, f32)>>,
    lyrics_scroll: ListState,
    lyric_plain_lines: Arc<Vec<String>>,
    lyrics_source: Option<(i64, String)>,
    lyric_follow: bool,
    /// Whether timing and editing controls are shown with the lyrics.
    lyric_tools: bool,
    lyric_index: Option<usize>,
    lyric_lines: Arc<Vec<mixdio_core::lyrics::LyricLine>>,
    media: Option<crate::media::Controls>,
    media_rx: mpsc::Receiver<crate::media::Event>,
    media_revision: Option<u64>,
}

fn cover_element(cover: Option<PathBuf>, size: f32, cx: &App) -> AnyElement {
    let large = size >= 48.;
    if let Some(path) = cover {
        covers::cover_image(path, size)
            .size(px(size))
            .flex_shrink_0()
            .object_fit(ObjectFit::Cover)
            .when(large, |d| d.rounded_xl())
            .when(!large, |d| d.rounded_lg())
            .into_any_element()
    } else {
        div()
            .size(px(size))
            .flex_shrink_0()
            .when(large, |d| d.rounded_xl())
            .when(!large, |d| d.rounded_lg())
            .bg(cx.theme().muted)
            .flex()
            .items_center()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child(Icon::new(IconName::Music))
            .into_any_element()
    }
}

fn collection_artwork(cover: Option<PathBuf>, size: f32, round: bool, cx: &App) -> AnyElement {
    let light = cx.theme().mode == ThemeMode::Light;
    let artwork = div()
        .w_full()
        .aspect_ratio(1.)
        .overflow_hidden()
        .bg(cx.theme().muted)
        .shadow(theme::StudioPalette::artwork_shadow(light))
        .when(round, |d| d.rounded_full())
        .when(!round, |d| d.rounded_2xl());
    match cover {
        Some(path) => artwork
            .child(
                covers::cover_image(path, size)
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .when(round, |image| image.rounded_full())
                    .when(!round, |image| image.rounded_2xl()),
            )
            .into_any_element(),
        None => artwork
            .flex()
            .items_center()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child(
                Icon::new(if round {
                    IconName::Users
                } else {
                    IconName::Music
                })
                .size_12(),
            )
            .into_any_element(),
    }
}

fn collage_tile(path: PathBuf, size: f32, quadrant: usize, cx: &App) -> AnyElement {
    let radius = px(16.);
    div()
        .w_full()
        .aspect_ratio(1.)
        .overflow_hidden()
        .bg(cx.theme().muted)
        .when(quadrant == 0, |d| d.rounded_tl(radius))
        .when(quadrant == 1, |d| d.rounded_tr(radius))
        .when(quadrant == 2, |d| d.rounded_bl(radius))
        .when(quadrant == 3, |d| d.rounded_br(radius))
        .child(
            covers::cover_image(path, size)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .when(quadrant == 0, |image| image.rounded_tl(radius))
                .when(quadrant == 1, |image| image.rounded_tr(radius))
                .when(quadrant == 2, |image| image.rounded_bl(radius))
                .when(quadrant == 3, |image| image.rounded_br(radius)),
        )
        .into_any_element()
}

fn register_bundled_fonts(cx: &App) {
    use std::borrow::Cow;
    let fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/fonts/Manrope-Regular.ttf"
        ))),
        Cow::Borrowed(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/fonts/Manrope-Medium.ttf"
        ))),
        Cow::Borrowed(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/fonts/Manrope-SemiBold.ttf"
        ))),
        Cow::Borrowed(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/fonts/Manrope-Bold.ttf"
        ))),
        Cow::Borrowed(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/fonts/Manrope-ExtraBold.ttf"
        ))),
        Cow::Borrowed(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/fonts/JetBrainsMono-Regular.ttf"
        ))),
        Cow::Borrowed(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/fonts/JetBrainsMono-Medium.ttf"
        ))),
    ];
    if let Err(err) = cx.text_system().add_fonts(fonts) {
        log::warn!("Could not register bundled fonts: {err:#}");
    }
}

/// Show the app. Other copies pass on what they were asked to do through `requests`.
pub fn run(requests: Option<mpsc::Receiver<crate::launch::Request>>) -> anyhow::Result<()> {
    let paths = AppPaths::discover()?;
    let startup_error = std::rc::Rc::new(std::cell::RefCell::new(None));
    let window_error = startup_error.clone();
    gpui_kit::application()
        .with_assets(assets::AppAssets)
        .run(move |cx| {
            register_bundled_fonts(cx);
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            cx.bind_keys([
                KeyBinding::new("enter", ActivateCollection, Some("CollectionCard")),
                KeyBinding::new("space", ActivateCollection, Some("CollectionCard")),
                KeyBinding::new(
                    "ctrl-right",
                    NextTrack,
                    Some("Player && !Input && !PopupMenu"),
                ),
                KeyBinding::new(
                    "ctrl-left",
                    PreviousTrack,
                    Some("Player && !Input && !PopupMenu"),
                ),
                KeyBinding::new("ctrl-k", FocusSearch, Some("Player && !PopupMenu")),
                KeyBinding::new("/", FocusSearch, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new(
                    "shift-right",
                    SeekForward,
                    Some("Player && !Input && !PopupMenu"),
                ),
                KeyBinding::new(
                    "shift-left",
                    SeekBackward,
                    Some("Player && !Input && !PopupMenu"),
                ),
                KeyBinding::new("up", MoveUp, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("down", MoveDown, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("left", MoveLeft, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("right", MoveRight, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("shift-up", ExtendUp, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new(
                    "shift-down",
                    ExtendDown,
                    Some("Player && !Input && !PopupMenu"),
                ),
                KeyBinding::new("ctrl-up", VolumeUp, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new(
                    "ctrl-down",
                    VolumeDown,
                    Some("Player && !Input && !PopupMenu"),
                ),
                KeyBinding::new("ctrl-a", SelectAll, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new(
                    "ctrl-s",
                    ToggleShuffle,
                    Some("Player && !Input && !PopupMenu"),
                ),
                KeyBinding::new(
                    "ctrl-r",
                    CycleRepeat,
                    Some("Player && !Input && !PopupMenu"),
                ),
                KeyBinding::new(
                    "ctrl-d",
                    FavoriteCurrent,
                    Some("Player && !Input && !PopupMenu"),
                ),
                KeyBinding::new(
                    "ctrl-n",
                    NewPlaylist,
                    Some("Player && !Input && !PopupMenu"),
                ),
                KeyBinding::new(
                    "ctrl-,",
                    OpenSettings,
                    Some("Player && !Input && !PopupMenu"),
                ),
                KeyBinding::new("alt-right", Forward, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("ctrl-m", Mute, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("ctrl-q", ShowQueue, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("ctrl-l", ShowLyrics, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("ctrl-f", FilterPage, Some("Player && !PopupMenu")),
                KeyBinding::new("ctrl-shift-m", MiniPlayerMode, Some("Player && !PopupMenu")),
                KeyBinding::new("f11", Fullscreen, Some("Player && !PopupMenu")),
                KeyBinding::new("alt-left", Back, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("escape", Escape, Some("Player && !PopupMenu")),
                KeyBinding::new("escape", Escape, Some("PlayerModal && !PopupMenu")),
                KeyBinding::new("pageup", PageUp, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("pagedown", PageDown, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("home", ScrollTop, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("end", ScrollBottom, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("ctrl-z", Undo, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new("f1", ShowShortcuts, Some("Player && !PopupMenu")),
                KeyBinding::new("?", ShowShortcuts, Some("Player && !Input && !PopupMenu")),
                KeyBinding::new(
                    "shift-/",
                    ShowShortcuts,
                    Some("Player && !Input && !PopupMenu"),
                ),
            ]);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let bounds = window_state::initial_bounds(&paths.data, cx);
            if let Err(error) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    window_min_size: Some(size(
                        px(window_state::MINIMUM.0),
                        px(window_state::MINIMUM.1),
                    )),
                    ..window_state::identity()
                },
                cx,
                move |window, cx| cx.new(|cx| MusicApp::new(paths, requests, window, cx)),
            ) {
                *window_error.borrow_mut() = Some(error.context("Could not open Mixdio"));
                cx.quit();
                return;
            }
            cx.activate(true);
        });
    match startup_error.borrow_mut().take() {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
