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
            let cover_size = (f32::from(window.viewport_size().height) - 420.).clamp(180., 380.);
            let player = self.render_player(cx);
            let cover = self.queue.current().and_then(|s| s.cover.clone());
            let title = self
                .queue
                .current()
                .map(|s| s.title.clone())
                .unwrap_or_else(|| "Nothing playing".into());
            let artist = self
                .queue
                .current()
                .map(|s| s.artist.clone())
                .unwrap_or_default();
            let badge = self
                .queue
                .current()
                .map(|s| (s.format_badge(), s.is_hires()));
            Some(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .p_8()
                            .gap_8()
                            .child(
                                div()
                                    .w(px(420.))
                                    .flex()
                                    .flex_col()
                                    .justify_center()
                                    .items_center()
                                    .gap_4()
                                    .child(cover_element(cover, cover_size, cx))
                                    .child(
                                        div()
                                            .w_full()
                                            .text_3xl()
                                            .text_center()
                                            .line_clamp(2)
                                            .font_weight(FontWeight::BOLD)
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_lg()
                                            .text_center()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(artist),
                                    )
                                    .when_some(badge, |d, (text, hires)| {
                                        d.child(
                                            div()
                                                .px_3()
                                                .py_1()
                                                .rounded_full()
                                                .bg(if hires {
                                                    palette.gold_bg
                                                } else {
                                                    palette.pill
                                                })
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(if hires {
                                                    palette.gold
                                                } else {
                                                    cx.theme().muted_foreground
                                                })
                                                .child(text),
                                        )
                                    })
                                    .child(
                                        Button::new("exit-fullscreen")
                                            .ghost()
                                            .small()
                                            .label("Back to library")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.fullscreen(window, cx)
                                            })),
                                    ),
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
                    .child(player)
                    .into_any_element(),
            )
        } else {
            None
        }
    }
}
