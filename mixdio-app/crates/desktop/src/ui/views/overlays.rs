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
            Overlay::SmartMix(None) => "New smart mix",
            Overlay::SmartMix(Some(_)) => "Edit smart mix",
            Overlay::SaveQueue => "Save queue as playlist",
            Overlay::Shortcuts => "Keyboard shortcuts",
            Overlay::ClearListening => "Clear listening history",
            Overlay::SignalPath => "Audio signal path",
            Overlay::AddToPlaylist(_) => "Add to playlist",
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
            | Overlay::Shortcuts
            | Overlay::AddToPlaylist(_) => "Close",
            _ => "Cancel",
        };
        let wide_modal = matches!(
            &overlay,
            Overlay::SignalPath | Overlay::Details(_) | Overlay::SmartMix(_) | Overlay::Shortcuts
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
            .w(px(match &overlay {
                Overlay::Shortcuts => 680.,
                _ if wide_modal => 520.,
                _ => 448.,
            }))
            .max_h((window.viewport_size().height - px(48.)).min(px(600.)))
            .overflow_y_scroll()
            .p_6()
            .rounded_2xl()
            .bg(palette.card)
            .border_1()
            .border_color(palette.hairline)
            .shadow(theme::StudioPalette::dialog_shadow(
                self.preferences.light_theme,
            ))
            .flex()
            .flex_col()
            .gap_3();
        // The button that carries out the dialog, placed beside the one that dismisses it.
        let mut action = None;
        match overlay {
            Overlay::RestoreBackup => {
                let (body, restore) = self.render_backup_review(cx);
                content = content.child(body);
                action = restore;
            }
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
            Overlay::SmartMix(id) => {
                let (body, save) = self.render_smart_mix(id, cx);
                content = content.child(body);
                action = Some(save);
            }
            Overlay::Shortcuts => {
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Keyboard shortcuts"),
                    )
                    .child(settings::shortcut_list(palette, cx));
            }
            Overlay::ClearListening => {
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Clear listening history?"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("This forgets every play, including play counts and recently played tracks. Favorites and playlists stay. It cannot be undone."),
                    );
                action = Some(
                    Button::new("confirm-clear-listening")
                        .danger()
                        .rounded_full()
                        .label("Clear history")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.send_library(LibraryCommand::ClearListening);
                            this.status = "Listening history cleared.".into();
                            this.close_overlay(window, cx);
                            cx.notify();
                        }))
                        .into_any_element(),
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
                    );
                action = Some(
                    Button::new("discard-and-close")
                        .danger()
                        .rounded_full()
                        .label("Discard edits and close")
                        .on_click(cx.listener(|this, _, window, _| {
                            this.metadata = None;
                            this.lyric_editor = None;
                            this.batch_editor = None;
                            window.remove_window();
                        }))
                        .into_any_element(),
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
                durations = durations.child(
                    Button::new("timer-track")
                        .small()
                        .rounded_full()
                        .px_3()
                        .label("End of this track")
                        .disabled(!(self.is_playing || self.loading))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.stop_after_track();
                            this.close_overlay(window, cx);
                        })),
                );
                content = content.child(durations);
                if self.sleep_timer.is_some() {
                    content = content.child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .text_color(cx.theme().primary)
                            .child(format!("Active: {}", self.timer_label)),
                    );
                    action = Some(
                        Button::new("cancel-timer")
                            .rounded_full()
                            .label("Cancel timer")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cancel_timer();
                                this.close_overlay(window, cx);
                                cx.notify();
                            }))
                            .into_any_element(),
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
                    );
                action = Some(
                    Button::new("discard-metadata")
                        .danger()
                        .rounded_full()
                        .label("Discard changes")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.metadata = None;
                            this.lyric_editor = None;
                            this.batch_editor = None;
                            this.close_overlay(window, cx);
                            if back {
                                this.go_back(window, cx);
                            } else {
                                this.navigate(page.clone(), window, cx);
                            }
                        }))
                        .into_any_element(),
                );
            }
            Overlay::CreatePlaylist | Overlay::RenamePlaylist(_) | Overlay::SaveQueue => {
                let renaming = matches!(overlay, Overlay::RenamePlaylist(_));
                content =
                    content
                        .child(div().text_xl().font_weight(FontWeight::EXTRA_BOLD).child(
                            if renaming {
                                "Rename playlist"
                            } else if matches!(overlay, Overlay::SaveQueue) {
                                "Save queue as playlist"
                            } else {
                                "New playlist"
                            },
                        ))
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(if renaming {
                                    "Its tracks, order, and artwork stay as they are."
                                } else if matches!(overlay, Overlay::SaveQueue) {
                                    "Keeps every track in the queue, in this order."
                                } else {
                                    "Fill it by dragging tracks onto it, or from any track's menu."
                                }),
                        )
                        .child(inputs::field(&self.playlist_name));
                action = Some(
                    Button::new("confirm-create-playlist")
                        .primary()
                        .rounded_full()
                        .label(if renaming {
                            "Save changes"
                        } else {
                            "Create playlist"
                        })
                        .disabled(self.playlist_name.read(cx).value().trim().is_empty())
                        .on_click(cx.listener(|this, _, window, cx| this.save_playlist(window, cx)))
                        .into_any_element(),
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
                    .child(inputs::field(&self.relocate_path));
                action = Some(
                    Button::new("confirm-relocate")
                        .primary()
                        .rounded_full()
                        .label("Save and scan")
                        .disabled(self.scanning || empty)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.submit_relocate_folder(window, cx)
                        }))
                        .into_any_element(),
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
                    );
                action = Some(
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
                        }))
                        .into_any_element(),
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
                                .disabled(is_cue || song.is_outside())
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
                                .disabled(self.rg_progress.is_some() || song.is_outside())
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

            Overlay::AddToPlaylist(songs) => {
                let typed = self.playlist_name.read(cx).value().trim().to_owned();
                let wanted = typed.to_lowercase();
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Add to playlist"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(match &songs[..] {
                                [id] => self
                                    .snapshot
                                    .songs
                                    .iter()
                                    .find(|song| song.id == *id)
                                    .map(|song| song.title.clone())
                                    .unwrap_or_default(),
                                _ => count_label(songs.len(), "track"),
                            }),
                    )
                    .child(inputs::field(&self.playlist_name));
                let mut known = false;
                for playlist in &self.snapshot.playlists {
                    let name = playlist.name.to_lowercase();
                    known |= name == wanted;
                    if !name.contains(&wanted) {
                        continue;
                    }
                    let id = playlist.id;
                    let present: std::collections::HashSet<_> =
                        playlist.entries.iter().map(|entry| entry.song_id).collect();
                    let complete = songs.iter().all(|song| present.contains(song));
                    let songs = songs.clone();
                    content = content.child(
                        div()
                            .id(("pick-playlist", id as usize))
                            .tab_index(0)
                            .key_context("CollectionCard")
                            .role(gpui_kit::accesskit::Role::Button)
                            .aria_label(format!("Add to {}", playlist.name))
                            .flex_shrink_0()
                            .h(px(40.))
                            .px_3()
                            .rounded_lg()
                            .border_1()
                            .border_color(palette.hairline)
                            .focus_visible(|d| d.border_color(cx.theme().primary))
                            .hover(|d| d.bg(palette.card_high))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                Icon::new(IconName::ListMusic)
                                    .size_4()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(playlist.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(if complete {
                                        "Already there".into()
                                    } else {
                                        count_label(playlist.entries.len(), "track")
                                    }),
                            )
                            .on_action({
                                let songs = songs.clone();
                                cx.listener(move |this, _: &ActivateCollection, window, cx| {
                                    this.add_to_playlist(id, songs.clone());
                                    this.close_overlay(window, cx);
                                })
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.add_to_playlist(id, songs.clone());
                                this.close_overlay(window, cx);
                            })),
                    );
                }
                if !typed.is_empty() && !known {
                    action = Some(
                        Button::new("create-with-tracks")
                            .primary()
                            .rounded_full()
                            .label("Create and add")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_playlist(window, cx)),
                            )
                            .into_any_element(),
                    );
                }
            }
            Overlay::DeletePlaylist(id) => {
                let name = self
                    .snapshot
                    .playlists
                    .iter()
                    .find(|playlist| playlist.id == id)
                    .map_or("this playlist", |playlist| playlist.name.as_str());
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child(format!("Delete {name}?")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("This removes the playlist, and can be undone. Your music files remain untouched."),
                    );
                action = Some(
                    Button::new("confirm-delete")
                        .danger()
                        .rounded_full()
                        .label("Delete playlist")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.delete_playlist(id);
                            this.close_overlay(window, cx);
                            cx.notify();
                        }))
                        .into_any_element(),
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
                    );
                action = Some(
                    Button::new("confirm-remove-folder")
                        .danger()
                        .rounded_full()
                        .label("Remove folder")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.send_library(LibraryCommand::RemoveFolder(root.clone()));
                            this.close_overlay(window, cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
        }
        content = content.child(
            div()
                .mt_2()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("close-overlay")
                        .ghost()
                        .rounded_full()
                        .px_4()
                        .label(dismiss_label)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_overlay(window, cx);
                            cx.notify();
                        })),
                )
                .children(action),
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
