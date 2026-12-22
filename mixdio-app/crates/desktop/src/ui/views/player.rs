// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Edge-to-edge bottom studio Now Playing dock:
//! - Left: Cover art, title/artist, favorite, and clickable Signal Path badge
//! - Center: Centered transport controls above a wide seek bar with tabular timestamps
//! - Right: DSP/EQ shortcut, Lyrics, Queue, Sleep Timer, Volume, and Fullscreen

use super::*;

impl MusicApp {
    pub(in crate::ui) fn render_player(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let light = self.preferences.light_theme;
        let active_tint = self.active_artwork_tint(cx);
        let current = self.queue.current().cloned();
        let disabled = current.is_none() || self.metadata_busy();
        let title = current
            .as_ref()
            .map(|s| s.title.clone())
            .unwrap_or_else(|| "Nothing playing".into());
        let artist = current
            .as_ref()
            .map(|s| s.artist.clone())
            .unwrap_or_else(|| "Select a track or press Space".into());

        // Signal Path pill (clickable to open full Signal Path Inspector modal).
        let signal_pill = current.as_ref().map(|song| {
            let (badge_text, bit_perfect, hires) = if let Some(sp) = &self.signal_path {
                let mut label = sp.short_badge();
                if sp.bit_perfect {
                    label.push_str(" · Bit-Perfect");
                } else if sp.exclusive {
                    label.push_str(" · Direct");
                }
                (label, sp.bit_perfect, sp.is_hires())
            } else {
                (song.format_badge(), false, song.is_hires())
            };
            let (bg, fg, dot) = if bit_perfect {
                (palette.emerald_bg, palette.emerald, palette.emerald)
            } else if hires {
                (palette.gold_bg, palette.gold, palette.gold)
            } else {
                (
                    palette.pill,
                    cx.theme().muted_foreground,
                    cx.theme().muted_foreground,
                )
            };
            div()
                .id("dock-signal-pill")
                .cursor_pointer()
                .px_2()
                .py(px(2.))
                .rounded_full()
                .bg(bg)
                .flex()
                .items_center()
                .gap_1()
                .hover(|d| d.opacity(0.85))
                .child(div().size(px(6.)).rounded_full().bg(dot))
                .child(
                    div()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .truncate()
                        .child(badge_text),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_overlay(Overlay::SignalPath, window, cx);
                    cx.notify();
                }))
        });

        // Left zone: elevated artwork + title/artist + heart + signal path pill.
        let mut left = div()
            .w(relative(0.30))
            .min_w(px(250.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_3()
            .child(
                Button::new("player-artwork")
                    .ghost()
                    .p_0()
                    .size(px(56.))
                    .accessibility_label(if self.immersive {
                        "Exit fullscreen"
                    } else {
                        "Open fullscreen"
                    })
                    .tooltip("Fullscreen · F11")
                    .child(motion::enter(
                        div()
                            .rounded_xl()
                            .overflow_hidden()
                            .shadow(theme::StudioPalette::artwork_shadow(light))
                            .child(cover_element(
                                current.as_ref().and_then(|s| s.cover.clone()),
                                56.,
                                cx,
                            )),
                        SharedString::from(format!(
                            "player-cover-{}-{}",
                            current.as_ref().map_or(0, |s| s.id),
                            current.as_ref().map_or(0, |s| s.details.modified_ns)
                        )),
                        self.preferences.reduce_motion,
                    ))
                    .on_click(cx.listener(|this, _, window, cx| this.fullscreen(window, cx))),
            );

        let mut meta_col = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(cx.theme().foreground)
                            .child(title),
                    )
                    .children(current.as_ref().map(|song| {
                        let song_id = song.id;
                        let fav = song.favorite;
                        let fav_label = if fav { "Remove favorite" } else { "Favorite" };
                        Button::new("player-favorite")
                            .ghost()
                            .small()
                            .rounded_full()
                            .icon(
                                Icon::new(IconName::Heart)
                                    .size_3()
                                    .when(fav, |icon| icon.text_color(cx.theme().primary)),
                            )
                            .accessibility_label(fav_label)
                            .selected(fav)
                            .toggled(fav)
                            .tooltip(fav_label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send_library(LibraryCommand::Favorite(song_id));
                                cx.notify();
                            }))
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(artist),
                    )
                    .children(signal_pill),
            );
        meta_col = meta_col.overflow_hidden();
        left = left.child(meta_col);

        // Center zone: shape-morphing transport controls + wide seek bar.
        let play_pause_btn = Button::new("play-pause")
            .primary()
            .size(px(40.))
            .p_0()
            .when(self.is_playing, |b| b.rounded_xl())
            .when(!self.is_playing, |b| b.rounded_full())
            .icon(
                Icon::new(if self.is_playing {
                    IconName::Pause
                } else {
                    IconName::Play
                })
                .size_4(),
            )
            .accessibility_label(if self.is_playing { "Pause" } else { "Play" })
            .disabled(
                self.loading
                    || self.metadata_busy()
                    || (disabled && !self.rows.iter().any(|row| matches!(row, Row::Song { .. }))),
            )
            .tooltip(if self.loading {
                "Loading audio…"
            } else {
                "Play / pause · Space"
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.toggle();
                this.queue_changed();
                cx.notify();
            }));

        let transport = div()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                Button::new("shuffle")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(
                        Icon::new(IconName::Shuffle)
                            .size_4()
                            .when(self.queue.shuffle, |icon| {
                                icon.text_color(cx.theme().primary)
                            }),
                    )
                    .accessibility_label(if self.queue.shuffle {
                        "Shuffle on"
                    } else {
                        "Shuffle off"
                    })
                    .selected(self.queue.shuffle)
                    .toggled(self.queue.shuffle)
                    .tooltip("Shuffle")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.queue.set_shuffle(!this.queue.shuffle);
                        this.persist_modes();
                        this.queue_changed();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("previous")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(Icon::new(IconName::SkipBack).size_4())
                    .accessibility_label("Previous track")
                    .disabled(disabled)
                    .tooltip("Previous / restart")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.previous();
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .when(self.is_playing, |d| d.rounded_xl())
                    .when(!self.is_playing, |d| d.rounded_full())
                    .shadow(theme::StudioPalette::glow_shadow(cx.theme().primary))
                    .child(play_pause_btn),
            )
            .child(
                Button::new("next")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(Icon::new(IconName::SkipForward).size_4())
                    .accessibility_label("Next track")
                    .disabled(disabled)
                    .tooltip("Next")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.next();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("repeat")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(
                        Icon::new(if self.queue.repeat == RepeatMode::One {
                            IconName::Repeat1
                        } else {
                            IconName::Repeat
                        })
                        .size_4()
                        .when(self.queue.repeat != RepeatMode::Off, |icon| {
                            icon.text_color(cx.theme().primary)
                        }),
                    )
                    .accessibility_label(format!("Repeat: {:?}", self.queue.repeat))
                    .selected(self.queue.repeat != RepeatMode::Off)
                    .toggled(self.queue.repeat != RepeatMode::Off)
                    .tooltip(format!("Repeat: {:?}", self.queue.repeat))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.queue.repeat = this.queue.repeat.cycle();
                        this.sync_preload();
                        this.persist_modes();
                        cx.notify();
                    })),
            );

        let seek_row = div()
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .w(px(40.))
                    .text_right()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(duration_label(self.position)),
            )
            .child(
                div().flex_1().child(
                    Slider::new(&self.seek)
                        .horizontal()
                        .disabled(disabled || self.duration <= 0.),
                ),
            )
            .child(
                div()
                    .w(px(40.))
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(duration_label(self.duration)),
            );

        let center = div()
            .flex_1()
            .min_w(px(280.))
            .max_w(px(560.))
            .mx_auto()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .child(transport)
            .child(seek_row);

        // Right zone: DSP shortcut, Lyrics drawer, Queue drawer, Sleep timer, Volume, Fullscreen.
        let dsp_active = !self.preferences.audio_effects.is_bit_perfect_bypass();
        let lyrics_active =
            self.right_drawer == Some(RightDrawer::Lyrics) || self.page == Page::Lyrics;
        let queue_active =
            self.right_drawer == Some(RightDrawer::Queue) || self.page == Page::Queue;
        let right = div()
            .w(relative(0.30))
            .min_w(px(250.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_end()
            .gap_1()
            .child(
                Button::new("dock-dsp")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(
                        Icon::new(IconName::AudioWaveform)
                            .size_4()
                            .when(dsp_active, |icon| icon.text_color(cx.theme().primary)),
                    )
                    .accessibility_label("DSP and Equalizer")
                    .selected(
                        self.page == Page::Settings && self.settings_tab == SettingsTab::DspEq,
                    )
                    .tooltip("DSP & Equalizer")
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.immersive {
                            this.fullscreen(window, cx);
                        }
                        this.settings_tab = SettingsTab::DspEq;
                        this.navigate(Page::Settings, window, cx);
                    })),
            )
            .child(
                Button::new("show-lyrics")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(
                        Icon::new(IconName::Mic)
                            .size_4()
                            .when(lyrics_active, |icon| icon.text_color(cx.theme().primary)),
                    )
                    .accessibility_label("Lyrics panel")
                    .selected(lyrics_active)
                    .tooltip("Lyrics · Ctrl+L")
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.immersive {
                            this.fullscreen(window, cx);
                            this.right_drawer = Some(RightDrawer::Lyrics);
                        } else if this.right_drawer == Some(RightDrawer::Lyrics) {
                            this.right_drawer = None;
                        } else {
                            this.right_drawer = Some(RightDrawer::Lyrics);
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new("show-queue")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(
                        Icon::new(IconName::ListMusic)
                            .size_4()
                            .when(queue_active, |icon| icon.text_color(cx.theme().primary)),
                    )
                    .accessibility_label("Up next queue panel")
                    .selected(queue_active)
                    .tooltip("Up next · Ctrl+Q")
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.immersive {
                            this.fullscreen(window, cx);
                            this.right_drawer = Some(RightDrawer::Queue);
                        } else if this.right_drawer == Some(RightDrawer::Queue) {
                            this.right_drawer = None;
                        } else {
                            this.right_drawer = Some(RightDrawer::Queue);
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new("sleep-timer")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(
                        Icon::new(IconName::Clock)
                            .size_4()
                            .when(self.sleep_timer.is_some(), |icon| {
                                icon.text_color(cx.theme().primary)
                            }),
                    )
                    .accessibility_label(if self.timer_label.is_empty() {
                        "Sleep timer".to_owned()
                    } else {
                        format!("Sleep timer · {}", self.timer_label)
                    })
                    .selected(self.sleep_timer.is_some())
                    .tooltip(if self.timer_label.is_empty() {
                        "Sleep timer".into()
                    } else {
                        format!("Sleep timer · {}", self.timer_label)
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_overlay(Overlay::SleepTimer, window, cx);
                        cx.notify();
                    })),
            )
            .child(div().w(px(1.)).h(px(18.)).mx_1().bg(palette.hairline))
            .child(
                Button::new("mute")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(
                        Icon::new(if self.muted {
                            IconName::VolumeX
                        } else {
                            IconName::Volume2
                        })
                        .size_4(),
                    )
                    .accessibility_label(if self.muted { "Unmute" } else { "Mute" })
                    .tooltip("Mute · Ctrl+M")
                    .on_click(cx.listener(|this, _, _, cx| this.mute(cx))),
            )
            .child(
                div()
                    .w(px(90.))
                    .flex_shrink_0()
                    .child(Slider::new(&self.volume).horizontal()),
            )
            .child(
                Button::new("fullscreen-player")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(Icon::new(IconName::Maximize).size_4())
                    .accessibility_label(if self.immersive {
                        "Exit fullscreen"
                    } else {
                        "Fullscreen"
                    })
                    .tooltip("Fullscreen · F11")
                    .on_click(cx.listener(|this, _, window, cx| this.fullscreen(window, cx))),
            );

        let mut dock = div()
            .h(px(84.))
            .w_full()
            .px_5()
            .rounded_2xl()
            .border_1()
            .border_color(palette.hairline)
            .shadow(theme::StudioPalette::dock_shadow(light))
            .flex()
            .items_center()
            .gap_4()
            .child(left)
            .child(center)
            .child(right);

        if let Some(tint) = active_tint {
            let wash_alpha = if light { 0.14 } else { 0.22 };
            dock = dock.bg(linear_gradient(
                90.,
                linear_color_stop(tint.opacity(wash_alpha), 0.0),
                linear_color_stop(palette.dock, 0.55),
            ));
        } else {
            dock = dock.bg(palette.dock);
        }

        div()
            .w_full()
            .flex_shrink_0()
            .px_4()
            .pb_3()
            .pt_1()
            .child(dock)
            .into_any_element()
    }
}
