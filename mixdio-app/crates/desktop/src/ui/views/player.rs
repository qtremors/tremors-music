// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Playback controls, shared by the dock that floats over the page and by fullscreen.

use super::*;
use crate::ui::assets::Solid;

/// Solid and tinted for a favorite, an outline otherwise.
pub(in crate::ui) fn favorite_icon(favorite: bool, cx: &App) -> Icon {
    if favorite {
        Solid::Heart.icon().text_color(cx.theme().primary)
    } else {
        Icon::new(IconName::Heart)
    }
}

impl MusicApp {
    pub(in crate::ui) fn playback_disabled(&self) -> bool {
        self.queue.current().is_none() || self.metadata_busy()
    }

    /// Format and signal state of the playing track. Opens the signal path inspector.
    pub(in crate::ui) fn signal_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let palette = self.studio_palette();
        self.queue.current().map(|song| {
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
                .flex_shrink_0()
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
                .into_any_element()
        })
    }

    pub(in crate::ui) fn favorite_button(
        &self,
        id: &'static str,
        song: &Song,
        cx: &mut Context<Self>,
    ) -> Button {
        let song_id = song.id;
        let favorite = song.favorite;
        let label = if favorite {
            "Remove favorite"
        } else {
            "Favorite"
        };
        Button::new(id)
            .ghost()
            .small()
            .rounded_full()
            .icon(favorite_icon(favorite, cx).size_4())
            .accessibility_label(label)
            .toggled(favorite)
            .tooltip(label)
            .disabled(song.is_outside())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.send_library(LibraryCommand::Favorite(song_id));
                cx.notify();
            }))
    }

    /// Shuffle, previous, play, next, and repeat.
    pub(in crate::ui) fn transport_controls(&self, large: bool, cx: &mut Context<Self>) -> Div {
        let disabled = self.playback_disabled();
        let icon = px(if large { 20. } else { 16. });
        let size = if large {
            gpui_kit::component::Size::Large
        } else {
            gpui_kit::component::Size::Small
        };
        let play_pause_btn = Button::new("play-pause")
            .primary()
            .size(px(if large { 52. } else { 38. }))
            .p_0()
            .rounded_full()
            .icon(
                if self.is_playing {
                    Solid::Pause
                } else {
                    Solid::Play
                }
                .icon()
                .size(px(if large { 24. } else { 18. })),
            )
            .accessibility_label(if self.is_playing { "Pause" } else { "Play" })
            .disabled(
                self.loading
                    || self.metadata_busy()
                    || (disabled && self.snapshot.songs.is_empty()),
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

        div()
            .flex()
            .items_center()
            .justify_center()
            .when(large, |d| d.gap_5())
            .when(!large, |d| d.gap_2())
            .child(
                Button::new("shuffle")
                    .ghost()
                    .with_size(size)
                    .rounded_full()
                    .icon(
                        Icon::new(IconName::Shuffle)
                            .size(icon)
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
                    .tooltip("Shuffle · Ctrl+S")
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_shuffle(cx))),
            )
            .child(
                Button::new("previous")
                    .ghost()
                    .with_size(size)
                    .rounded_full()
                    .icon(Solid::Previous.icon().size(icon))
                    .accessibility_label("Previous track")
                    .disabled(disabled)
                    .tooltip("Previous / restart · Ctrl+Left")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.previous();
                        cx.notify();
                    })),
            )
            .child(play_pause_btn)
            .child(
                Button::new("next")
                    .ghost()
                    .with_size(size)
                    .rounded_full()
                    .icon(Solid::Next.icon().size(icon))
                    .accessibility_label("Next track")
                    .disabled(disabled)
                    .tooltip("Next · Ctrl+Right")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.next();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("repeat")
                    .ghost()
                    .with_size(size)
                    .rounded_full()
                    .icon(
                        Icon::new(if self.queue.repeat == RepeatMode::One {
                            IconName::Repeat1
                        } else {
                            IconName::Repeat
                        })
                        .size(icon)
                        .when(self.queue.repeat != RepeatMode::Off, |icon| {
                            icon.text_color(cx.theme().primary)
                        }),
                    )
                    .accessibility_label(format!("Repeat: {:?}", self.queue.repeat))
                    .selected(self.queue.repeat != RepeatMode::Off)
                    .toggled(self.queue.repeat != RepeatMode::Off)
                    .tooltip(match self.queue.repeat {
                        RepeatMode::Off => "Repeat: off · Ctrl+R",
                        RepeatMode::All => "Repeat: all · Ctrl+R",
                        RepeatMode::One => "Repeat: this track · Ctrl+R",
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.cycle_repeat(cx))),
            )
    }

    /// Elapsed time, seek bar, and length. In fullscreen the times line up with the artwork's edges.
    pub(in crate::ui) fn seek_controls(&self, large: bool, cx: &mut Context<Self>) -> Div {
        let disabled = self.playback_disabled();
        div()
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .w(px(40.))
                    .when(!large, |d| d.text_right())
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
                    .id("track-length")
                    .w(px(44.))
                    .when(large, |d| d.text_right())
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .cursor_pointer()
                    .hover(|d| d.text_color(cx.theme().foreground))
                    .child(if self.preferences.show_remaining && self.duration > 0. {
                        format!(
                            "-{}",
                            duration_label((self.duration - self.position).max(0.))
                        )
                    } else {
                        duration_label(self.duration)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.preferences.show_remaining = !this.preferences.show_remaining;
                        this.save_preferences_soon();
                        cx.notify();
                    })),
            )
    }

    pub(in crate::ui) fn mute_button(&self, cx: &mut Context<Self>) -> Button {
        let volume = self.preferences.volume;
        let icon = match volume {
            _ if self.muted => IconName::VolumeX,
            v if v < 0.01 => IconName::VolumeX,
            v if v < 0.34 => IconName::Volume,
            v if v < 0.67 => IconName::Volume1,
            _ => IconName::Volume2,
        };
        let label = if self.muted { "Unmute" } else { "Mute" };
        Button::new("mute")
            .ghost()
            .small()
            .rounded_full()
            .icon(Icon::new(icon).size_4())
            .accessibility_label(label)
            .tooltip(format!(
                "Volume {:.0}% · {label} with Ctrl+M",
                volume * 100.
            ))
            .on_click(cx.listener(|this, _, _, cx| this.mute(cx)))
    }

    pub(in crate::ui) fn wheel_volume(
        &mut self,
        event: &ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // One notch of a wheel is 5%, and a touchpad moves in proportion.
        const NOTCH: f32 = 48.;
        let moved = f32::from(event.delta.pixel_delta(px(NOTCH / 3.)).y);
        if moved != 0. {
            let step = (moved / NOTCH * 0.05).clamp(-0.1, 0.1);
            self.set_volume(self.preferences.volume + step, window, cx);
        }
        cx.stop_propagation();
    }

    pub(in crate::ui) fn volume_controls(&self, width: f32, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, window, cx| {
                this.wheel_volume(event, window, cx)
            }))
            .child(self.mute_button(cx))
            .child(
                div()
                    .w(px(width))
                    .flex_shrink_0()
                    .child(Slider::new(&self.volume).horizontal()),
            )
    }

    pub(in crate::ui) fn render_dock(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.studio_palette();
        let light = self.preferences.light_theme;
        let active_tint = self.active_artwork_tint(cx);
        let current = self.queue.current().cloned();
        let (_, width) = self.dock_frame(window);
        // A narrow window keeps the controls people reach for and drops what has a home elsewhere.
        let narrow = width < 820.;
        let title = current
            .as_ref()
            .map_or_else(|| "Nothing playing".into(), |song| song.title.clone());
        let artist = current.as_ref().map_or_else(
            || "Select a track or press Space".into(),
            |song| song.artist.clone(),
        );
        let signal_pill = (width >= 900.).then(|| self.signal_pill(cx)).flatten();
        let favorite = current
            .as_ref()
            .map(|song| self.favorite_button("player-favorite", song, cx));

        // Title and artist lead to where the track comes from.
        let menu = current.as_ref().map(|song| {
            let place = Place {
                queue_index: self.queue.current_index(),
                playlist: None,
            };
            self.track_menu(song, place, false, cx)
        });
        let playing = current.is_some();
        let artist_page = current
            .as_ref()
            .map(|song| mixdio_core::browsing::artist_page(song));

        let left = div()
            .id("dock-track")
            .flex_1()
            .flex_basis(px(0.))
            .min_w_0()
            .flex()
            .items_center()
            .gap_3()
            .child(
                Button::new("player-artwork")
                    .ghost()
                    .p_0()
                    .size(px(52.))
                    .flex_shrink_0()
                    .accessibility_label("Open fullscreen")
                    .tooltip("Fullscreen · F11")
                    .child(motion::enter(
                        div().child(cover_element(
                            current.as_ref().and_then(|s| s.cover.clone()),
                            52.,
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
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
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
                                    .id("dock-title")
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(cx.theme().foreground)
                                    .when(playing, |d| {
                                        d.cursor_pointer()
                                            .hover(|d| d.text_color(cx.theme().primary).underline())
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.show_current(window, cx)
                                            }))
                                    })
                                    .child(title),
                            )
                            .children(favorite.map(|button| button.flex_shrink_0())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .id("dock-artist")
                                    .truncate()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .when_some(artist_page, |d, page| {
                                        d.cursor_pointer()
                                            .hover(|d| {
                                                d.text_color(cx.theme().foreground).underline()
                                            })
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.navigate(page.clone(), window, cx)
                                            }))
                                    })
                                    .child(artist),
                            )
                            .children(signal_pill),
                    ),
            );

        let left = match menu {
            Some(menu) => left.context_menu(menu).into_any_element(),
            None => left.into_any_element(),
        };

        let center = div()
            .w(relative(if narrow { 0.38 } else { 0.42 }))
            .max_w(px(560.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.))
            .child(self.transport_controls(false, cx))
            .child(self.seek_controls(false, cx));

        let dsp_active = !self.preferences.audio_effects.is_bit_perfect_bypass();
        let lyrics_active =
            self.right_drawer == Some(RightDrawer::Lyrics) || self.page == Page::Lyrics;
        let queue_active =
            self.right_drawer == Some(RightDrawer::Queue) || self.page == Page::Queue;
        let effects = (!narrow).then(|| {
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
                .selected(self.page == Page::Settings && self.settings_tab == SettingsTab::DspEq)
                .tooltip("DSP & Equalizer")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.settings_tab = SettingsTab::DspEq;
                    this.navigate(Page::Settings, window, cx);
                }))
        });
        let right = div()
            .flex_1()
            .flex_basis(px(0.))
            .min_w_0()
            .flex()
            .items_center()
            .justify_end()
            .gap_1()
            .children(effects)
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
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.right_drawer == Some(RightDrawer::Lyrics) {
                            this.right_drawer = None;
                        } else {
                            this.right_drawer = Some(RightDrawer::Lyrics);
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .rounded_full()
                    .drag_over::<Drag>({
                        let mark = cx.theme().primary;
                        move |d, _, _, _| d.bg(mark.opacity(0.4))
                    })
                    .on_drop(cx.listener(|this, drag: &Drag, _, cx| {
                        this.drop_on_queue(drag, None);
                        cx.notify();
                    }))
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.right_drawer == Some(RightDrawer::Queue) {
                                    this.right_drawer = None;
                                } else {
                                    this.right_drawer = Some(RightDrawer::Queue);
                                }
                                cx.notify();
                            })),
                    ),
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
            .child(self.volume_controls(if narrow { 60. } else { 84. }, cx))
            .child(
                Button::new("mini-player")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(Icon::new(IconName::PictureInPicture2).size_4())
                    .accessibility_label("Mini player")
                    .tooltip("Mini player · Ctrl+Shift+M")
                    .on_click(
                        cx.listener(|this, _, window, cx| this.enter_mini_player(window, cx)),
                    ),
            )
            .child(
                Button::new("fullscreen-player")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(Icon::new(IconName::Maximize).size_4())
                    .accessibility_label("Fullscreen")
                    .tooltip("Fullscreen · F11")
                    .on_click(cx.listener(|this, _, window, cx| this.fullscreen(window, cx))),
            );

        // Opaque, so the page never shows through where the artwork colours the dock.
        let surface = active_tint.map_or(palette.dock, |tint| {
            palette
                .dock
                .blend(tint.opacity(if light { 0.14 } else { 0.22 }))
        });
        div()
            .size_full()
            .px_4()
            .pt(px(columns::DOCK_GAP))
            .pb(px(columns::DOCK_MARGIN))
            .child(
                div()
                    .size_full()
                    // Rows underneath must not react to the pointer.
                    .occlude()
                    .px_4()
                    .rounded_2xl()
                    .border_1()
                    .border_color(palette.outline)
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(surface, 0.0),
                        linear_color_stop(palette.dock, 0.55),
                    ))
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(left)
                    .child(center)
                    .child(right),
            )
            .into_any_element()
    }
}
