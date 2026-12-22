// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Fullscreen artwork and lyrics composition.

use super::*;

impl MusicApp {
    pub(in crate::ui) fn render_fullscreen(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.immersive {
            let palette = self.studio_palette();
            let light = self.preferences.light_theme;
            let active_tint = self.active_artwork_tint(cx);
            let cover_size = (f32::from(window.viewport_size().height) - 390.).clamp(210., 360.);
            let player = self.render_player(cx);
            let current = self.queue.current().cloned();
            let cover = current.as_ref().and_then(|s| s.cover.clone());
            let title = current
                .as_ref()
                .map(|s| s.title.clone())
                .unwrap_or_else(|| "Nothing playing".into());
            let artist_album = current
                .as_ref()
                .map(|s| {
                    if s.album.is_empty() {
                        s.artist.clone()
                    } else {
                        format!("{} — {}", s.artist, s.album)
                    }
                })
                .unwrap_or_default();
            let badge = current.as_ref().map(|s| (s.format_badge(), s.is_hires()));

            let top_bar = div()
                .px_8()
                .pt_5()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(cx.theme().muted_foreground)
                        .child("NOW PLAYING · AMBIENT MODE"),
                )
                .child(
                    Button::new("exit-fullscreen")
                        .ghost()
                        .small()
                        .rounded_full()
                        .icon(Icon::new(IconName::ChevronDown).size_4())
                        .label("Back to library")
                        .on_click(cx.listener(|this, _, window, cx| this.fullscreen(window, cx))),
                );

            let mut root = div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(top_bar)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .px_10()
                        .py_4()
                        .gap_10()
                        .child(
                            div()
                                .w(px(420.))
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .items_center()
                                .gap_4()
                                .child(
                                    div()
                                        .size(px(cover_size))
                                        .rounded_2xl()
                                        .overflow_hidden()
                                        .shadow(theme::StudioPalette::artwork_shadow(light))
                                        .child(cover_element(cover, cover_size, cx)),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .mt_2()
                                        .text_3xl()
                                        .text_center()
                                        .line_clamp(2)
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .text_base()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_center()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(artist_album),
                                )
                                .when_some(badge, |d, (text, hires)| {
                                    d.child(
                                        div()
                                            .id("fullscreen-signal-pill")
                                            .cursor_pointer()
                                            .px_3()
                                            .py_1()
                                            .rounded_full()
                                            .bg(if hires { palette.gold_bg } else { palette.pill })
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if hires {
                                                palette.gold
                                            } else {
                                                cx.theme().muted_foreground
                                            })
                                            .hover(|h| h.opacity(0.85))
                                            .child(text)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.open_overlay(Overlay::SignalPath, window, cx);
                                                cx.notify();
                                            })),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(self.render_lyrics(cx)),
                        ),
                )
                .child(player);

            if let Some(tint) = active_tint {
                root = root.bg(linear_gradient(
                    145.,
                    linear_color_stop(tint.opacity(if light { 0.24 } else { 0.42 }), 0.0),
                    linear_color_stop(cx.theme().background, 0.82),
                ));
            } else {
                root = root.bg(cx.theme().background);
            }

            Some(root.into_any_element())
        } else {
            None
        }
    }
}
