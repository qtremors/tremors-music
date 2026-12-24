// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Tabbed, max-width Refined Dark Studio Settings:
//! Audio Output | DSP & EQ | Playback | Library | Appearance | Backup

use super::*;
use mixdio_core::playback::resampler::ResamplerQuality;

fn studio_card(title: &str, subtitle: &str, palette: theme::StudioPalette, cx: &App) -> Div {
    let mut card = div()
        .p_6()
        .rounded_2xl()
        .bg(palette.card)
        .border_1()
        .border_color(palette.hairline)
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .child(title.to_owned()),
                )
                .when(!subtitle.is_empty(), |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(subtitle.to_owned()),
                    )
                }),
        );
    card = card.w_full();
    card
}

fn setting_row(title: &str, description: &str, control: impl IntoElement, cx: &App) -> Div {
    div()
        .w_full()
        .py_2()
        .flex()
        .items_center()
        .justify_between()
        .gap_6()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(description.to_owned()),
                ),
        )
        .child(div().flex_shrink_0().child(control))
}

/// Every global shortcut with its action, in two columns.
pub(in crate::ui) fn shortcut_list(palette: theme::StudioPalette, cx: &App) -> Div {
    let mut grid = div().flex().flex_wrap().mx_neg_3();
    for (keys, action) in [
        ("Space", "Play / pause"),
        ("Ctrl + Left / Right", "Previous / next track"),
        ("Left / Right", "Seek 5 seconds, or move in a grid"),
        ("Shift + Left / Right", "Seek 10 seconds"),
        ("Ctrl + Up / Down", "Volume"),
        ("Ctrl + M", "Mute / unmute"),
        ("Ctrl + S", "Shuffle"),
        ("Ctrl + R", "Repeat"),
        ("Ctrl + D", "Favorite the playing track"),
        ("Up / Down", "Move through a list"),
        ("Enter", "Play or open the selection"),
        ("Ctrl or Shift + click", "Select several"),
        ("Shift + Up / Down", "Extend the selection"),
        ("Ctrl + A", "Select everything listed"),
        ("Delete", "Remove from playlist or queue"),
        ("Ctrl + Z", "Undo the last removal"),
        ("Ctrl + F", "Filter this page"),
        ("Ctrl + K or /", "Search the library"),
        ("Alt + Left / Right", "Back / forward"),
        ("Ctrl + N", "New playlist"),
        ("Ctrl + Q", "Up Next panel"),
        ("Ctrl + L", "Lyrics panel"),
        ("Ctrl + Shift + M", "Mini player"),
        ("F11", "Fullscreen"),
        ("Ctrl + ,", "Settings"),
        ("F1 or ?", "Keyboard shortcuts"),
        ("Escape", "Clear, close, or leave"),
    ] {
        grid = grid.child(
            div()
                .w(relative(0.5))
                .px_3()
                .py_1()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(action),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .px_3()
                        .py(px(2.))
                        .rounded_full()
                        .bg(palette.pill)
                        .border_1()
                        .border_color(palette.hairline)
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .child(keys),
                ),
        );
    }
    grid
}

impl MusicApp {
    pub(in crate::ui) fn render_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        // Segmented pill category tab bar.
        let mut pill_strip = div()
            .p_1()
            .rounded_full()
            .bg(palette.card)
            .border_1()
            .border_color(palette.hairline)
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1();
        for tab in SettingsTab::ALL {
            let active = self.settings_tab == tab;
            pill_strip = pill_strip.child(
                Button::new(SharedString::from(format!("settings-tab-{tab:?}")))
                    .small()
                    .rounded_full()
                    .px_3()
                    .label(tab.label())
                    .selected(active)
                    .when(active, |b| b.primary())
                    .when(!active, |b| b.ghost())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_tab = tab;
                        this.page_scroll.set_offset(point(px(0.), px(0.)));
                        #[cfg(any(windows, target_os = "linux"))]
                        if tab == SettingsTab::AudioOutput {
                            this.refresh_output_devices();
                        }
                        cx.notify();
                    })),
            );
        }
        let tabs = div()
            .flex_shrink_0()
            .px_8()
            .pb_4()
            .flex()
            .items_center()
            .child(pill_strip);

        let body_content: AnyElement = match self.settings_tab {
            SettingsTab::AudioOutput => self.render_settings_audio_output(cx),
            SettingsTab::DspEq => self.render_sound_settings(cx),
            SettingsTab::Playback => self.render_settings_playback(cx),
            SettingsTab::Library => self.render_settings_library(cx),
            SettingsTab::Appearance => self.render_settings_appearance(cx),
            SettingsTab::Backup => self.render_settings_backup(cx),
        };

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(tabs)
            .child(
                div()
                    .id("settings-content")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_8()
                    .pb(px(columns::DOCK_SPACE + 16.))
                    .child(
                        div()
                            .w_full()
                            .max_w(px(860.))
                            .flex()
                            .flex_col()
                            .gap_5()
                            .child(body_content)
                            .child(
                                div()
                                    .pt_2()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!(
                                        "Mixdio Studio · v{} · 100% Local & Offline · Pure-Rust Audio Pipeline",
                                        env!("CARGO_PKG_VERSION")
                                    )),
                            ),
                    )
                    .track_scroll(&self.page_scroll)
                    .vertical_scrollbar(&self.page_scroll),
            )
            .into_any_element()
    }

    fn render_settings_audio_output(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let mut container = div().flex().flex_col().gap_5();

        // Output device picker card.
        #[cfg(any(windows, target_os = "linux"))]
        {
            let mut dev_list = div().flex().flex_col().gap_2();
            let is_default_sel = self.preferences.output_device.is_none();
            dev_list = dev_list.child(
                div()
                    .id("output-dev-default")
                    .cursor_pointer()
                    .px_4()
                    .py_3()
                    .rounded_xl()
                    .bg(if is_default_sel {
                        cx.theme().primary.opacity(0.10)
                    } else {
                        cx.theme().background
                    })
                    .border_1()
                    .border_color(if is_default_sel {
                        cx.theme().primary
                    } else {
                        palette.hairline
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(Icon::new(IconName::Headphones).size_4().text_color(
                                if is_default_sel {
                                    cx.theme().primary
                                } else {
                                    cx.theme().muted_foreground
                                },
                            ))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("System Default Device"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child("Follows your OS primary audio output"),
                                    ),
                            ),
                    )
                    .when(is_default_sel, |d| {
                        d.child(
                            Icon::new(IconName::Check)
                                .size_4()
                                .text_color(cx.theme().primary),
                        )
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.preferences.output_device = None;
                        this.sync_output_config();
                        this.persist_modes();
                        cx.notify();
                    })),
            );

            for (idx, dev) in self.output_devices.iter().enumerate() {
                let selected = self.preferences.output_device.as_deref() == Some(dev.name.as_str());
                let name = dev.name.clone();
                let rate_range = format!(
                    "{}{}",
                    dev.summary(),
                    if dev.is_default { " · OS Default" } else { "" }
                );
                dev_list = dev_list.child(
                    div()
                        .id(("output-dev", idx))
                        .cursor_pointer()
                        .px_4()
                        .py_3()
                        .rounded_xl()
                        .bg(if selected {
                            cx.theme().primary.opacity(0.10)
                        } else {
                            cx.theme().background
                        })
                        .border_1()
                        .border_color(if selected {
                            cx.theme().primary
                        } else {
                            palette.hairline
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .min_w_0()
                                .child(Icon::new(IconName::HardDrive).size_4().text_color(
                                    if selected {
                                        cx.theme().primary
                                    } else {
                                        cx.theme().muted_foreground
                                    },
                                ))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(dev.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(rate_range),
                                        ),
                                ),
                        )
                        .when(selected, |d| {
                            d.child(
                                Icon::new(IconName::Check)
                                    .size_4()
                                    .text_color(cx.theme().primary),
                            )
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.preferences.output_device = Some(name.clone());
                            this.sync_output_config();
                            this.persist_modes();
                            cx.notify();
                        })),
                );
            }

            let device_card = studio_card(
                "Output Device (DAC / Interface)",
                "Select a dedicated USB DAC, headphone amp, or audio interface without changing your OS default.",
                palette,
                cx,
            )
            .child(dev_list)
            .child(
                div().flex().justify_end().child(
                    Button::new("refresh-audio-devices")
                        .small()
                        .ghost()
                        .rounded_full()
                        .label("Refresh devices")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_output_devices();
                            cx.notify();
                        })),
                ),
            );
            container = container.child(device_card);

            // Output mode + resampler quality card.
            let mode_buttons = div()
                .p(px(3.))
                .rounded_full()
                .bg(palette.pill)
                .flex()
                .flex_wrap()
                .gap_1()
                .children(
                    [
                        audio::output::OutputMode::Shared,
                        audio::output::OutputMode::Exclusive,
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, mode)| {
                        let active = self.preferences.output_mode == mode;
                        Button::new(("out-mode", i))
                            .small()
                            .rounded_full()
                            .label(mode.label())
                            .selected(active)
                            .when(active, |b| b.primary())
                            .when(!active, |b| b.ghost())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.preferences.output_mode = mode;
                                this.sync_output_config();
                                this.persist_modes();
                                cx.notify();
                            }))
                    }),
                );

            let resampler_buttons = div()
                .p(px(3.))
                .rounded_full()
                .bg(palette.pill)
                .flex()
                .flex_wrap()
                .gap_1()
                .children(ResamplerQuality::ALL.into_iter().enumerate().map(|(i, q)| {
                    let active = self.preferences.resampler_quality == q;
                    Button::new(("resampler-q", i))
                        .small()
                        .rounded_full()
                        .label(q.label())
                        .selected(active)
                        .when(active, |b| b.primary())
                        .when(!active, |b| b.ghost())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.preferences.resampler_quality = q;
                            this.sync_output_config();
                            this.persist_modes();
                            cx.notify();
                        }))
                }));

            let engine_card = studio_card(
                "Playback Engine & Resampling",
                "Exclusive / Direct Rate negotiates the track's native sample rate directly with your DAC (WASAPI Exclusive on Windows, native ALSA/PipeWire rate on Linux).",
                palette,
                cx,
            )
            .child(setting_row(
                "Output mode",
                "Switch to Exclusive for native sample-rate switching and bit-perfect passthrough",
                mode_buttons,
                cx,
            ))
            .child(div().h(px(1.)).bg(palette.hairline))
            .child(setting_row(
                "Sinc resampler quality",
                "Rubato Blackman-Harris windowed-sinc filter used only when source and device rates differ",
                resampler_buttons,
                cx,
            ));
            container = container.child(engine_card);
        }

        // Active Signal Path summary card.
        let sp_card = if let Some(sp) = &self.signal_path {
            studio_card(
                "Active Signal Path",
                "Real-time audit of the current playback chain.",
                palette,
                cx,
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .child(format!(
                                "{} · {:.1} kHz{} → {} ({}, {:.1} kHz)",
                                sp.source_codec,
                                sp.source_sample_rate as f64 / 1000.0,
                                sp.source_bit_depth
                                    .map(|b| format!(" · {b}-bit"))
                                    .unwrap_or_default(),
                                sp.output_device,
                                sp.output_mode,
                                sp.output_sample_rate as f64 / 1000.0,
                            )),
                    )
                    .child(
                        Button::new("open-signal-path-modal")
                            .small()
                            .primary()
                            .rounded_full()
                            .px_4()
                            .label("Inspect full chain")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_overlay(Overlay::SignalPath, window, cx);
                                cx.notify();
                            })),
                    ),
            )
        } else {
            studio_card(
                "Active Signal Path",
                "Start playing a track to inspect live codec, DSP, resampling, and DAC output telemetry.",
                palette,
                cx,
            )
        };
        container = container.child(sp_card);
        container.into_any_element()
    }

    fn render_settings_playback(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let rg_status = if let Some((done, total, current)) = &self.rg_progress {
            format!("Scanning {done}/{total} · {current}")
        } else {
            "Computes ITU-R BS.1770 / EBU R128 loudness (-18 LUFS) & 4× true peak offline and writes standard ReplayGain 2.0 tags.".into()
        };

        let playback_card = studio_card(
            "Playback & ReplayGain",
            "Control gapless preloading and offline loudness normalization.",
            palette,
            cx,
        )
        .child(setting_row(
            "Gapless playback",
            "Pre-decode the next local track in the queue for sample-accurate transitions",
            Switch::new("gapless-playback")
                .checked(self.preferences.gapless)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.preferences.gapless = *checked;
                    this.persist_modes();
                    this.sync_preload();
                    cx.notify();
                })),
            cx,
        ))
        .child(div().h(px(1.)).bg(palette.hairline))
        .child(setting_row(
            "Autoplay similar music",
            "When the queue ends, continue with related tracks from your library",
            Switch::new("autoplay")
                .checked(self.preferences.autoplay)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.set_autoplay(*checked);
                    cx.notify();
                })),
            cx,
        ))
        .when(cfg!(windows), |card| {
            card.child(div().h(px(1.)).bg(palette.hairline))
                .child(setting_row(
                    "Keep playing when closed",
                    "Closing the window leaves Mixdio in the notification area. Quit it from the icon's menu",
                    Switch::new("close-to-tray")
                        .checked(self.preferences.close_to_tray)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.preferences.close_to_tray = *checked;
                            this.persist_modes();
                            cx.notify();
                        })),
                    cx,
                ))
        })
        .child(div().h(px(1.)).bg(palette.hairline))
        .child(setting_row(
            "Normalize with ReplayGain",
            "Apply embedded ReplayGain track/album loudness tags with peak limiting",
            Switch::new("replaygain-toggle")
                .checked(self.preferences.replay_gain)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.preferences.replay_gain = *checked;
                    this.persist_modes();
                    this.sync_preload();
                    this.status = "ReplayGain applies on the next track start.".into();
                    cx.notify();
                })),
            cx,
        ))
        .child(div().h(px(1.)).bg(palette.hairline))
        .child(setting_row(
            "Prefer album ReplayGain",
            "Preserve intended track-to-track dynamics across full albums",
            Switch::new("album-replaygain")
                .checked(self.preferences.album_replay_gain)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.preferences.album_replay_gain = *checked;
                    this.persist_modes();
                    this.sync_preload();
                    cx.notify();
                })),
            cx,
        ))
        .child(div().h(px(1.)).bg(palette.hairline))
        .child(setting_row(
            "Offline EBU R128 ReplayGain scanner",
            &rg_status,
            Button::new("scan-all-replaygain")
                .small()
                .primary()
                .rounded_full()
                .px_4()
                .label(if self.rg_progress.is_some() {
                    "Scanning…"
                } else {
                    "Scan library albums"
                })
                .disabled(
                    self.scanning || self.rg_progress.is_some() || self.snapshot.songs.is_empty(),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.library.cancel.store(false, Ordering::Relaxed);
                    this.status = "Analyzing ReplayGain (EBU R128)…".into();
                    this.send_library(LibraryCommand::ScanReplayGain {
                        song_ids: Vec::new(),
                        album_mode: true,
                    });
                    cx.notify();
                })),
            cx,
        ));

        let history_card = studio_card(
            "Listening history",
            "Used by the Listening page, Most played, and smart mixes. It is stored only on this computer.",
            palette,
            cx,
        )
        .child(setting_row(
            "Remember what I play",
            "A track counts after half of it, or four minutes",
            Switch::new("remember-listening")
                .checked(self.preferences.remember_listening)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.preferences.remember_listening = *checked;
                    this.save_preferences();
                    cx.notify();
                })),
            cx,
        ))
        .child(div().h(px(1.)).bg(palette.hairline))
        .child(setting_row(
            "Clear listening history",
            "Forget all plays, play counts, and recently played tracks",
            Button::new("clear-listening")
                .danger()
                .small()
                .rounded_full()
                .label("Clear history")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_overlay(Overlay::ClearListening, window, cx);
                })),
            cx,
        ));

        let shortcuts = studio_card(
            "Keyboard Shortcuts",
            "Press F1 or ? anywhere to see these.",
            palette,
            cx,
        )
        .child(shortcut_list(palette, cx));

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(playback_card)
            .child(history_card)
            .child(shortcuts)
            .into_any_element()
    }

    fn render_settings_library(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let lib_card = studio_card(
            "Library Monitoring & Formats",
            "Supports FLAC, ALAC, WAV, AIFF, CAF, WavPack (.wv), Monkey's Audio (.ape), DSD (.dsf/.dff), Opus, Ogg Vorbis, MP3/MP2/MP1, AAC/M4A, MKA/WebM, and CUE sheets.",
            palette,
            cx,
        )
        .child(setting_row(
            "Automatically watch music folders",
            "Detect added, modified, or removed audio files and CUE sheets in the background",
            Switch::new("watch-toggle")
                .checked(self.preferences.watch_folders)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.preferences.watch_folders = *checked;
                    this.persist_modes();
                    cx.notify();
                })),
            cx,
        ))
        .child(div().h(px(1.)).bg(palette.hairline))
        .child(setting_row(
            "Manage music folders & exclusions",
            "Add folders, relocate drives, or configure minimum track duration filters",
            Button::new("goto-folders")
                .small()
                .rounded_full()
                .label("Open Music folders")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.navigate(Page::Folders, window, cx);
                })),
            cx,
        ))
        .child(div().h(px(1.)).bg(palette.hairline))
        .child(setting_row(
            "Library check-up",
            "Find duplicate tracks, split albums, and missing tags or artwork",
            Button::new("goto-checkup")
                .small()
                .rounded_full()
                .label("Open check-up")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.navigate(Page::CheckUp, window, cx);
                })),
            cx,
        ))
        .child(div().h(px(1.)).bg(palette.hairline))
        .child(setting_row(
            "Clean unused artwork cache",
            "Remove orphaned thumbnail PNGs from the local cover cache",
            Button::new("clean-covers")
                .small()
                .rounded_full()
                .label("Clean cache")
                .disabled(self.scanning)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.send_library(LibraryCommand::CleanArtwork);
                    this.status = "Unused artwork cleanup requested.".into();
                    cx.notify();
                })),
            cx,
        ));

        let reset_card = studio_card(
            "Reset Library Database",
            "Clears indexed tracks, playlists, favorites, and play history. Your audio files on disk are never deleted.",
            palette,
            cx,
        )
        .child(
            div()
                .flex()
                .gap_3()
                .child(
                    Button::new("reset-keep")
                        .danger()
                        .small()
                        .rounded_full()
                        .label("Reset, keep folders")
                        .disabled(self.scanning)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_overlay(Overlay::Reset(false), window, cx);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("reset-all")
                        .danger()
                        .small()
                        .rounded_full()
                        .label("Reset everything")
                        .disabled(self.scanning)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_overlay(Overlay::Reset(true), window, cx);
                            cx.notify();
                        })),
                ),
        );

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(lib_card)
            .child(reset_card)
            .into_any_element()
    }

    fn render_settings_appearance(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let theme_buttons = div()
            .p(px(3.))
            .rounded_full()
            .bg(palette.pill)
            .flex()
            .gap_1()
            .child({
                let active = self.preferences.follow_system;
                Button::new("theme-system")
                    .small()
                    .rounded_full()
                    .label("Match system")
                    .selected(active)
                    .when(active, |b| b.primary())
                    .when(!active, |b| b.ghost())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.preferences.follow_system = true;
                        this.apply_theme(window, cx);
                        this.persist_modes();
                    }))
            })
            .child({
                let active = !self.preferences.follow_system
                    && !self.preferences.light_theme
                    && !self.preferences.oled_theme;
                Button::new("theme-dark")
                    .small()
                    .rounded_full()
                    .label("Obsidian Dark")
                    .selected(active)
                    .when(active, |b| b.primary())
                    .when(!active, |b| b.ghost())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.preferences.follow_system = false;
                        this.preferences.light_theme = false;
                        this.preferences.oled_theme = false;
                        this.apply_theme(window, cx);
                        this.persist_modes();
                    }))
            })
            .child({
                let active = !self.preferences.follow_system
                    && !self.preferences.light_theme
                    && self.preferences.oled_theme;
                Button::new("theme-oled")
                    .small()
                    .rounded_full()
                    .label("Pure OLED")
                    .selected(active)
                    .when(active, |b| b.primary())
                    .when(!active, |b| b.ghost())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.preferences.follow_system = false;
                        this.preferences.light_theme = false;
                        this.preferences.oled_theme = true;
                        this.apply_theme(window, cx);
                        this.persist_modes();
                    }))
            })
            .child({
                let active = !self.preferences.follow_system && self.preferences.light_theme;
                Button::new("theme-light")
                    .small()
                    .rounded_full()
                    .label("Crisp Light")
                    .selected(active)
                    .when(active, |b| b.primary())
                    .when(!active, |b| b.ghost())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.preferences.follow_system = false;
                        this.preferences.light_theme = true;
                        this.apply_theme(window, cx);
                        this.persist_modes();
                    }))
            });

        let mut accents = div().flex().flex_wrap().gap_2();
        for (name, swatch) in [
            ("Red", 0xfa2d48u32),
            ("Blue", 0x4f8eff),
            ("Purple", 0xb36bff),
            ("Orange", 0xff9f2e),
            ("Teal", 0x2dd4bf),
            ("Green", 0x34d399),
            ("Neutral", 0xd4d4dc),
        ] {
            let active = self.preferences.accent == name;
            accents = accents.child(
                div()
                    .id(SharedString::from(format!("accent-chip-{name}")))
                    .cursor_pointer()
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .border_1()
                    .border_color(if active {
                        cx.theme().primary
                    } else {
                        palette.hairline
                    })
                    .bg(if active {
                        cx.theme().primary.opacity(0.18)
                    } else {
                        palette.pill
                    })
                    .hover(|h| h.bg(palette.card_high))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().size(px(10.)).rounded_full().bg(rgb(swatch)))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(if active {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if active {
                                cx.theme().primary
                            } else {
                                cx.theme().foreground
                            })
                            .child(name),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.preferences.accent = name.into();
                        this.apply_theme(window, cx);
                        this.persist_modes();
                    })),
            );
        }

        studio_card(
            "Appearance & Interface",
            "Refined surface depth, accent color, and motion preferences.",
            palette,
            cx,
        )
        .child(setting_row(
            "Surface theme",
            "Choose between Obsidian Dark, true-black OLED, or Crisp Light",
            theme_buttons,
            cx,
        ))
        .child(div().h(px(1.)).bg(palette.hairline))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child("Accent color"),
                )
                .child(accents),
        )
        .child(div().h(px(1.)).bg(palette.hairline))
        .child(setting_row(
            "Show artwork in song lists",
            "Display album thumbnails in track tables",
            Switch::new("artwork-toggle")
                .checked(self.preferences.show_artwork)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.preferences.show_artwork = *checked;
                    this.persist_modes();
                    cx.notify();
                })),
            cx,
        ))
        .child(div().h(px(1.)).bg(palette.hairline))
        .child(setting_row(
            "Reduce motion",
            "Disable page transitions and artwork entrance animations",
            Switch::new("reduce-motion")
                .checked(self.preferences.reduce_motion)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.preferences.reduce_motion = *checked;
                    this.persist_modes();
                    cx.notify();
                })),
            cx,
        ))
        .into_any_element()
    }

    fn render_settings_backup(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        studio_card(
            "Local Curation Backup & Restore",
            "Export playlists, smart mixes, favorites, play history, DSP/EQ presets, and custom artwork into a portable archive. Your audio files stay untouched.",
            palette,
            cx,
        )
        .child(
            div()
                .flex()
                .gap_3()
                .child(
                    Button::new("backup-curation")
                        .primary()
                        .small()
                        .rounded_full()
                        .px_4()
                        .label("Save backup")
                        .disabled(self.picking_file || self.scanning)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pick_file(file_tasks::FileTask::Backup);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("restore-curation")
                        .small()
                        .rounded_full()
                        .label("Review & restore backup…")
                        .disabled(self.picking_file || self.scanning)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pick_file(file_tasks::FileTask::RestoreBackup);
                            cx.notify();
                        })),
                ),
        )
        .into_any_element()
    }
}
