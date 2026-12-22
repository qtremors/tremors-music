// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Confirmation dialogs, playlist selection, and track details.

use super::*;

impl MusicApp {
    pub(in crate::ui) fn render_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let overlay = self.overlay.clone()?;
        let palette = self.studio_palette();
        let title = match &overlay {
            Overlay::RestoreBackup => "Restore library curation",
            Overlay::SleepTimer => "Sleep timer",
            Overlay::CloseUnsaved => "Unsaved changes",
            Overlay::DiscardEdits(..) => "Unsaved changes",
            Overlay::CreatePlaylist => "New playlist",
            Overlay::RenamePlaylist(_) => "Rename playlist",
            Overlay::CreateSmartPlaylist => "New smart mix",
            Overlay::SignalPath => "Audio signal path",
            Overlay::AddToPlaylist(_) | Overlay::AddManyToPlaylist(_) => "Add to playlist",
            Overlay::DeletePlaylist(_) => "Delete playlist",
            Overlay::RemoveFolder(_) => "Remove music folder",
            Overlay::Reset(_) => "Reset library",
            Overlay::Details(_) => "Track details",
            Overlay::RelocateFolder(_) => "Relocate music folder",
        };
        let dismiss_label = match &overlay {
            Overlay::Details(_)
            | Overlay::SignalPath
            | Overlay::SleepTimer
            | Overlay::AddToPlaylist(_)
            | Overlay::AddManyToPlaylist(_) => "Close",
            _ => "Cancel",
        };
        let wide_modal = matches!(
            &overlay,
            Overlay::SignalPath | Overlay::Details(_) | Overlay::CreateSmartPlaylist
        );
        let mut panel = div()
            .occlude()
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .child(div().absolute().inset_0().on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.close_overlay(window, cx);
                    cx.notify();
                }),
            ));
        let mut content = div()
            .id("overlay-panel")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .role(gpui_kit::accesskit::Role::Dialog)
            .aria_label(title)
            .w(px(if wide_modal { 520. } else { 448. }))
            .max_h((window.viewport_size().height - px(48.)).min(px(600.)))
            .overflow_y_scroll()
            .p_6()
            .rounded_2xl()
            .bg(palette.card)
            .border_1()
            .border_color(palette.hairline)
            .shadow(theme::StudioPalette::dock_shadow(
                self.preferences.light_theme,
            ))
            .flex()
            .flex_col()
            .gap_3();
        match overlay {
            Overlay::RestoreBackup => content = content.child(self.render_backup_review(cx)),
            Overlay::SignalPath => {
                content = content.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Icon::new(IconName::Activity)
                                        .size_5()
                                        .text_color(cx.theme().primary),
                                )
                                .child(
                                    div()
                                        .text_xl()
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .child("Audio Signal Path"),
                                ),
                        )
                        .when_some(self.signal_path.as_ref(), |d, sp| {
                            let (badge, fg, bg) = if sp.bit_perfect {
                                ("BIT-PERFECT", palette.gold, palette.gold_bg)
                            } else if sp.dsp_stages.is_empty() {
                                ("HIGH-PRECISION", palette.emerald, palette.emerald_bg)
                            } else {
                                ("DSP ENHANCED", palette.emerald, palette.emerald_bg)
                            };
                            d.child(
                                div()
                                    .px_3()
                                    .py_1()
                                    .rounded_full()
                                    .bg(bg)
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(fg)
                                    .child(badge),
                            )
                        }),
                );

                if let Some(sp) = &self.signal_path {
                    let mono = cx.theme().mono_font_family.clone();
                    let stage_node = |icon: IconName,
                                      step_title: &str,
                                      detail: String,
                                      accent: Hsla,
                                      badge_bg: Hsla| {
                        div()
                            .w_full()
                            .p_3()
                            .rounded_xl()
                            .bg(cx.theme().background)
                            .border_1()
                            .border_color(palette.hairline)
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(36.))
                                    .rounded_full()
                                    .bg(badge_bg)
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Icon::new(icon).size_4().text_color(accent)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .font_family(mono.clone())
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(cx.theme().muted_foreground)
                                            .child(step_title.to_owned()),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(detail),
                                    ),
                            )
                    };
                    let connector = || {
                        div()
                            .pl(px(29.))
                            .child(div().w(px(2.)).h(px(12.)).bg(palette.hairline))
                    };

                    let source_desc = if sp.is_dsd {
                        format!(
                            "{} (1-bit / {:.2} MHz · {} ch) → 64-bit Blackman-Harris FIR to {:.1} kHz",
                            sp.source_codec,
                            sp.dsd_rate.unwrap_or(2_822_400) as f64 / 1_000_000.0,
                            sp.source_channels,
                            sp.output_sample_rate as f64 / 1000.0,
                        )
                    } else {
                        let bits = sp
                            .source_bit_depth
                            .map(|b| format!("{b}-bit"))
                            .unwrap_or_else(|| "float".into());
                        let kbps = sp
                            .source_bitrate_kbps
                            .map(|k| format!(" · {k} kbps"))
                            .unwrap_or_default();
                        format!(
                            "{} · {:.1} kHz · {bits} · {} ch{kbps}",
                            sp.source_codec,
                            sp.source_sample_rate as f64 / 1000.0,
                            sp.source_channels,
                        )
                    };

                    let mut chain = div().flex().flex_col().child(stage_node(
                        IconName::Disc3,
                        "SOURCE FILE",
                        source_desc,
                        if sp.is_hires() {
                            palette.gold
                        } else {
                            cx.theme().primary
                        },
                        if sp.is_hires() {
                            palette.gold_bg
                        } else {
                            palette.pill
                        },
                    ));

                    if let Some(rg_db) = sp.replay_gain_db {
                        chain = chain.child(connector()).child(stage_node(
                            IconName::Gauge,
                            "REPLAYGAIN (EBU R128)",
                            format!("{rg_db:+.2} dB applied (peak-protected)"),
                            palette.emerald,
                            palette.emerald_bg,
                        ));
                    }

                    let dsp_desc = if sp.dsp_stages.is_empty() {
                        "Bypassed — zero-touch direct pass".to_owned()
                    } else {
                        format!("64-bit float · {}", sp.dsp_stages.join(" → "))
                    };
                    chain = chain.child(connector()).child(stage_node(
                        IconName::AudioLines,
                        "DSP ENGINE",
                        dsp_desc,
                        if sp.dsp_stages.is_empty() {
                            palette.gold
                        } else {
                            palette.emerald
                        },
                        if sp.dsp_stages.is_empty() {
                            palette.gold_bg
                        } else {
                            palette.emerald_bg
                        },
                    ));

                    let resampler_desc = sp
                        .resampler
                        .clone()
                        .unwrap_or_else(|| "Bypassed — native sample rate matched".to_owned());
                    chain = chain.child(connector()).child(stage_node(
                        IconName::Cpu,
                        "SAMPLE RATE CONVERSION",
                        resampler_desc,
                        if sp.resampler.is_none() {
                            palette.gold
                        } else {
                            palette.emerald
                        },
                        if sp.resampler.is_none() {
                            palette.gold_bg
                        } else {
                            palette.emerald_bg
                        },
                    ));

                    let out_desc = format!(
                        "{} · {} · {:.1} kHz · {}-bit · {} ch",
                        sp.output_device,
                        sp.output_mode,
                        sp.output_sample_rate as f64 / 1000.0,
                        sp.output_bit_depth,
                        sp.output_channels,
                    );
                    chain = chain.child(connector()).child(stage_node(
                        IconName::Headphones,
                        "OUTPUT DEVICE (DAC)",
                        out_desc,
                        if sp.exclusive {
                            palette.gold
                        } else {
                            cx.theme().primary
                        },
                        if sp.exclusive {
                            palette.gold_bg
                        } else {
                            palette.pill
                        },
                    ));

                    content = content.child(chain).child(
                        div()
                            .pt_2()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .text_color(if sp.clipped_samples == 0 {
                                        palette.emerald
                                    } else {
                                        palette.gold
                                    })
                                    .child(format!("Clipped samples: {}", sp.clipped_samples)),
                            )
                            .child(
                                Button::new("sp-open-audio-settings")
                                    .small()
                                    .rounded_full()
                                    .label("Audio output settings")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.settings_tab = SettingsTab::AudioOutput;
                                        #[cfg(any(windows, target_os = "linux"))]
                                        this.refresh_output_devices();
                                        this.close_overlay(window, cx);
                                        this.navigate(Page::Settings, window, cx);
                                    })),
                            ),
                    );
                } else {
                    content = content.child(
                        div()
                            .py_4()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("Start playing a track to inspect live source codec, DSP chain, resampler, and DAC output telemetry."),
                    );
                }
            }
            Overlay::CreateSmartPlaylist => {
                let query_val = self.smart_query.read(cx).value().to_string();
                let name_val = self.smart_name.read(cx).value().to_string();
                let smart = mixdio_core::smart::Query::parse(&query_val);
                let match_count = self
                    .snapshot
                    .songs
                    .iter()
                    .filter(|s| smart.matches(s))
                    .count();
                let mut chips = div().flex().flex_wrap().gap_2();
                for (i, (label, expr)) in [
                    ("Hi-Res", "hires:true"),
                    ("Lossless", "lossless:true"),
                    ("DSD", "dsd:true"),
                    ("CUE", "cue:true"),
                    ("FLAC", "format:flac"),
                    ("96 kHz+", "rate>=96000"),
                    ("24-bit+", "bits>=24"),
                    ("No RG", "rg:missing"),
                    ("Unplayed", "unplayed:true"),
                ]
                .into_iter()
                .enumerate()
                {
                    let active_chip = query_val.contains(expr);
                    chips = chips.child(
                        div()
                            .id(("smart-chip", i))
                            .cursor_pointer()
                            .px_3()
                            .py(px(3.))
                            .rounded_full()
                            .border_1()
                            .border_color(if active_chip {
                                cx.theme().primary
                            } else {
                                palette.hairline
                            })
                            .bg(if active_chip {
                                cx.theme().primary.opacity(0.18)
                            } else {
                                palette.pill
                            })
                            .hover(|h| h.bg(palette.card_high))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if active_chip {
                                cx.theme().primary
                            } else {
                                cx.theme().foreground
                            })
                            .child(label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let existing = this.smart_query.read(cx).value().trim().to_owned();
                                let next = if existing.is_empty() {
                                    expr.to_owned()
                                } else if existing.contains(expr) {
                                    existing
                                } else {
                                    format!("{existing} {expr}")
                                };
                                this.smart_query
                                    .update(cx, |input, cx| input.set_value(next, window, cx));
                                cx.notify();
                            })),
                    );
                }
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("New Smart Mix"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Dynamic offline playlist evaluated against your local collection using space-separated rules."),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Name"),
                            )
                            .child(inputs::field(&self.smart_name)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Query rules"),
                            )
                            .child(inputs::field(&self.smart_query)),
                    )
                    .child(chips)
                    .child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .text_color(palette.emerald)
                            .child(format!(
                                "Matches {match_count} {} in your library right now",
                                if match_count == 1 { "track" } else { "tracks" }
                            )),
                    )
                    .child(
                        Button::new("confirm-create-smart")
                            .primary()
                            .rounded_full()
                            .label("Create smart mix")
                            .disabled(name_val.trim().is_empty() || query_val.trim().is_empty())
                            .on_click(cx.listener(|this, _, window, cx| {
                                let name = this.smart_name.read(cx).value().trim().to_owned();
                                let query = this.smart_query.read(cx).value().trim().to_owned();
                                if name.is_empty() || query.is_empty() {
                                    return;
                                }
                                let slug: String = name
                                    .to_lowercase()
                                    .chars()
                                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                                    .collect();
                                let id = format!(
                                    "custom:{slug}-{}",
                                    this.preferences.smart_playlists.len() + 1
                                );
                                this.preferences.smart_playlists.push(
                                    mixdio_core::smart::SmartPlaylist {
                                        id: id.clone(),
                                        name,
                                        query,
                                        builtin: false,
                                    },
                                );
                                this.persist_modes();
                                this.close_overlay(window, cx);
                                this.navigate(Page::SmartPlaylist(id), window, cx);
                            })),
                    );
            }
            Overlay::CloseUnsaved => {
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Close without saving?"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("Your edits have not been saved."),
                    )
                    .child(
                        Button::new("discard-and-close")
                            .danger()
                            .rounded_full()
                            .label("Discard edits and close")
                            .on_click(cx.listener(|this, _, window, _| {
                                this.metadata = None;
                                this.lyric_editor = None;
                                window.remove_window();
                            })),
                    );
            }
            Overlay::SleepTimer => {
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Sleep timer"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Let your music wind down gently."),
                    )
                    .child(
                        Switch::new("timer-finish-track")
                            .label("Finish the current track after the timer")
                            .checked(self.timer_finish_track)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.timer_finish_track = *checked;
                                cx.notify();
                            })),
                    )
                    .child(
                        Switch::new("timer-fade")
                            .label("Fade out over the final 10 seconds")
                            .checked(self.timer_fade)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.timer_fade = *checked;
                                cx.notify();
                            })),
                    );
                let mut durations = div().flex().flex_wrap().gap_2();
                for minutes in [5, 15, 30, 45, 60, 90] {
                    durations = durations.child(
                        Button::new(("timer-minutes", minutes as usize))
                            .small()
                            .rounded_full()
                            .px_3()
                            .label(format!("{minutes} min"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_timer(minutes, window, cx)
                            })),
                    );
                }
                content = content.child(durations);
                if self.sleep_timer.is_some() {
                    content = content
                        .child(
                            div()
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_xs()
                                .text_color(cx.theme().primary)
                                .child(format!("Active: {}", self.timer_label)),
                        )
                        .child(
                            Button::new("cancel-timer")
                                .rounded_full()
                                .label("Cancel timer")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cancel_timer();
                                    this.close_overlay(window, cx);
                                    cx.notify();
                                })),
                        );
                }
            }
            Overlay::DiscardEdits(page, back) => {
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Discard unsaved changes?"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("Your edits have not been saved."),
                    )
                    .child(
                        Button::new("discard-metadata")
                            .danger()
                            .rounded_full()
                            .label("Discard changes")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.metadata = None;
                                this.lyric_editor = None;
                                this.close_overlay(window, cx);
                                if back {
                                    this.go_back(window, cx);
                                } else {
                                    this.navigate(page.clone(), window, cx);
                                }
                            })),
                    );
            }
            Overlay::CreatePlaylist | Overlay::RenamePlaylist(_) => {
                let renaming = matches!(overlay, Overlay::RenamePlaylist(_));
                content =
                    content
                        .child(div().text_xl().font_weight(FontWeight::EXTRA_BOLD).child(
                            if renaming {
                                "Rename playlist"
                            } else {
                                "New playlist"
                            },
                        ))
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("A place for your favorite local tracks."),
                        )
                        .child(inputs::field(&self.playlist_name))
                        .child(
                            Button::new("confirm-create-playlist")
                                .primary()
                                .rounded_full()
                                .label(if renaming {
                                    "Save changes"
                                } else {
                                    "Create playlist"
                                })
                                .disabled(self.playlist_name.read(cx).value().trim().is_empty())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_playlist(window, cx)
                                })),
                        );
            }

            Overlay::RelocateFolder(_) => {
                let empty = self.relocate_path.read(cx).value().trim().is_empty();
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Relocate music folder"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Choose the new location for this folder. Tracks found at matching relative paths keep their playlists and favorites."),
                    )
                    .child(inputs::field(&self.relocate_path))
                    .child(
                        Button::new("confirm-relocate")
                            .primary()
                            .rounded_full()
                            .label("Save and scan")
                            .disabled(self.scanning || empty)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_relocate_folder(window, cx)
                            })),
                    );
            }

            Overlay::Reset(all) => {
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Reset your library?"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("Playlists, favorites and play counts will be removed. Your music files remain untouched."),
                    )
                    .child(
                        Button::new("confirm-reset")
                            .danger()
                            .rounded_full()
                            .label("Reset library")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.queue.clear();
                                this.stop();
                                this.send_library(LibraryCommand::Reset(all));
                                this.close_overlay(window, cx);
                                cx.notify();
                            })),
                    );
            }
            Overlay::Details(song) => {
                let fmt_opt = |value: Option<u32>, suffix: &str| match value {
                    Some(v) => format!("{v}{suffix}"),
                    None => "—".to_owned(),
                };
                let badge = song.format_badge();
                let hires = song.is_hires();
                let is_cue = song.is_cue_track();
                let mono = cx.theme().mono_font_family.clone();
                let rg_track = song
                    .details
                    .tags
                    .get("ReplayGain track")
                    .or_else(|| song.details.tags.get("ReplayGainTrackGain"))
                    .cloned()
                    .unwrap_or_else(|| "Not scanned".into());
                let rg_album = song
                    .details
                    .tags
                    .get("ReplayGain album")
                    .or_else(|| song.details.tags.get("ReplayGainAlbumGain"))
                    .cloned()
                    .unwrap_or_else(|| "—".into());
                let spec_cell = |label: &str, value: String| {
                    div().w(relative(0.5)).px_1().pb_2().child(
                        div()
                            .p_3()
                            .rounded_xl()
                            .bg(cx.theme().background)
                            .border_1()
                            .border_color(palette.hairline)
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(label.to_owned()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .font_family(mono.clone())
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(value),
                            ),
                    )
                };

                let mut specs = div()
                    .flex()
                    .flex_wrap()
                    .mx_neg_1()
                    .child(spec_cell("Format", song.details.format.clone()))
                    .child(spec_cell(
                        "Sample Rate",
                        if song.details.is_dsd {
                            format!(
                                "{:.2} MHz (DSD)",
                                song.details.dsd_rate.unwrap_or(2_822_400) as f64 / 1_000_000.0
                            )
                        } else {
                            fmt_opt(song.details.sample_rate, " Hz")
                        },
                    ))
                    .child(spec_cell(
                        "Bit Depth & Channels",
                        format!(
                            "{} · {}",
                            fmt_opt(song.details.bit_depth.map(u32::from), "-bit"),
                            fmt_opt(song.details.channels.map(u32::from), " ch")
                        ),
                    ))
                    .child(spec_cell(
                        "Bitrate & Size",
                        format!(
                            "{} · {:.1} MiB",
                            fmt_opt(song.details.bitrate, " kbps"),
                            song.details.file_size as f64 / 1048576.
                        ),
                    ))
                    .child(spec_cell("ReplayGain (Track)", rg_track))
                    .child(spec_cell("ReplayGain (Album)", rg_album))
                    .child(spec_cell(
                        "Track / Disc / Year",
                        format!(
                            "#{} · Disc {} · {}",
                            fmt_opt(song.track, ""),
                            fmt_opt(song.disc, ""),
                            fmt_opt(song.year, "")
                        ),
                    ))
                    .child(spec_cell(
                        "Genre & Plays",
                        format!(
                            "{} · {} plays",
                            if song.genre.trim().is_empty() {
                                "—"
                            } else {
                                song.genre.as_str()
                            },
                            song.play_count
                        ),
                    ));
                if !song.details.composer.is_empty() {
                    specs = specs.child(spec_cell("Composer", song.details.composer.clone()));
                }
                if !song.details.label.is_empty() || !song.details.catalog_number.is_empty() {
                    specs = specs.child(spec_cell(
                        "Label / Catalog",
                        format!("{} {}", song.details.label, song.details.catalog_number)
                            .trim()
                            .to_owned(),
                    ));
                }

                content = content
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_xl()
                                            .font_weight(FontWeight::EXTRA_BOLD)
                                            .child(song.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!("{} · {}", song.artist, song.album)),
                                    ),
                            )
                            .child(
                                div()
                                    .px_3()
                                    .py(px(3.))
                                    .rounded_full()
                                    .bg(if hires { palette.gold_bg } else { palette.pill })
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if hires {
                                        palette.gold
                                    } else {
                                        cx.theme().muted_foreground
                                    })
                                    .child(badge),
                            ),
                    )
                    .child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(song.path.display().to_string()),
                    )
                    .child(specs);

                let id = song.id;
                let title_for_rg = song.title.clone();
                content = content.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("details-edit-metadata")
                                .primary()
                                .small()
                                .rounded_full()
                                .px_4()
                                .label("Edit metadata")
                                .disabled(is_cue)
                                .tooltip(if is_cue {
                                    "CUE virtual tracks are defined by their .cue sheet"
                                } else {
                                    "Edit tags & embedded artwork"
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_metadata(id, window, cx)
                                })),
                        )
                        .child(
                            Button::new("details-scan-rg")
                                .small()
                                .rounded_full()
                                .label("Scan ReplayGain")
                                .disabled(self.rg_progress.is_some())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.library.cancel.store(false, Ordering::Relaxed);
                                    this.status =
                                        format!("Scanning ReplayGain for {title_for_rg}…");
                                    this.send_library(LibraryCommand::ScanReplayGain {
                                        song_ids: vec![id],
                                        album_mode: false,
                                    });
                                    this.close_overlay(window, cx);
                                    cx.notify();
                                })),
                        ),
                );
                if !song.details.tags.is_empty() {
                    let mut raw_tags = div()
                        .p_3()
                        .rounded_xl()
                        .bg(cx.theme().background)
                        .border_1()
                        .border_color(palette.hairline)
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(cx.theme().muted_foreground)
                                .child("RAW FILE TAGS"),
                        );
                    for (key, value) in song.details.tags {
                        raw_tags = raw_tags.child(
                            div()
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("{key}: {value}")),
                        );
                    }
                    content = content.child(raw_tags);
                }
            }

            Overlay::AddToPlaylist(_) | Overlay::AddManyToPlaylist(_) => {
                let songs = match &overlay {
                    Overlay::AddToPlaylist(id) => vec![*id],
                    Overlay::AddManyToPlaylist(ids) => ids.clone(),
                    _ => unreachable!(),
                };
                content = content.child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .child("Add to playlist"),
                );
                if self.snapshot.playlists.is_empty() {
                    content = content.child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("Create a playlist using the + button beside Playlists."),
                    );
                }
                for pl in &self.snapshot.playlists {
                    let id = pl.id;
                    let songs = songs.clone();
                    content = content.child(
                        Button::new(("pick-playlist", id as usize))
                            .rounded_full()
                            .label(pl.name.clone())
                            .w_full()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.send_library(LibraryCommand::AddManyToPlaylist(
                                    id,
                                    songs.clone(),
                                ));
                                this.close_overlay(window, cx);
                                cx.notify();
                            })),
                    );
                }
            }
            Overlay::DeletePlaylist(id) => {
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Delete this playlist?"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("This removes the playlist. Your music files remain untouched."),
                    )
                    .child(
                        Button::new("confirm-delete")
                            .danger()
                            .rounded_full()
                            .label("Delete playlist")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.send_library(LibraryCommand::DeletePlaylist(id));
                                this.close_overlay(window, cx);
                                cx.notify();
                            })),
                    );
            }
            Overlay::RemoveFolder(root) => {
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Remove this music folder?"),
                    )
                    .child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(root.display().to_string()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("Tracks unique to this folder will leave your library and playlists. Files on disk remain untouched."),
                    )
                    .child(
                        Button::new("confirm-remove-folder")
                            .danger()
                            .rounded_full()
                            .label("Remove folder")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.send_library(LibraryCommand::RemoveFolder(root.clone()));
                                this.close_overlay(window, cx);
                                cx.notify();
                            })),
                    );
            }
        }
        content = content.child(
            Button::new("close-overlay")
                .ghost()
                .rounded_full()
                .label(dismiss_label)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_overlay(window, cx);
                    cx.notify();
                })),
        );
        let content = content
            .track_scroll(&self.overlay_scroll)
            .vertical_scrollbar(&self.overlay_scroll)
            .focus_trap("modal-focus", &self.overlay_focus)
            .into_any_element();
        let content = motion::enter(
            div().child(content),
            "dialog-enter",
            self.preferences.reduce_motion,
        );
        panel = panel.child(content);
        Some(panel.into_any_element())
    }
}
