// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Variable-height lyric rows keep complete lines readable at every width.
use super::*;
impl MusicApp {
    pub(in crate::ui) fn render_lyrics(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let synced = !self.lyric_lines.is_empty();
        if !synced && self.lyric_plain_lines.is_empty() {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_4()
                .p_8()
                .child(self.render_lyric_tools(cx))
                .child(
                    div()
                        .size(px(80.))
                        .rounded_2xl()
                        .bg(palette.card)
                        .border_1()
                        .border_color(palette.hairline)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(IconName::Mic).size_10().text_color(cx.theme().primary)),
                )
                .child(
                    div()
                        .text_2xl()
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .child("Every song has a story"),
                )
                .child(
                    div()
                        .max_w(px(400.))
                        .text_sm()
                        .text_center()
                        .text_color(cx.theme().muted_foreground)
                        .child("Lyrics appear here when your track contains them. You can also place a matching .lrc, .ttml or .txt file beside your song."),
                )
                .into_any_element();
        }
        let lines = self.lyric_lines.clone();
        let plain = self.lyric_plain_lines.clone();
        let active = active_line(&lines, self.lyric_position());
        let position = self.lyric_position();
        let offset = self.lyric_offset();
        let this = cx.entity().downgrade();
        let lyrics = list(self.lyrics_scroll.clone(), move |index, window, cx| {
            this.update(cx, |this, cx| {
                let seconds = lines.get(index).map(|line| line.seconds);
                let text = if synced {
                    lines.get(index).map(|line| line.text.clone())
                } else {
                    plain.get(index).cloned()
                }
                .unwrap_or_default();
                let is_active = active == Some(index);
                let highlights: Vec<_> = if is_active {
                    lines
                        .get(index)
                        .into_iter()
                        .flat_map(|line| line.words.iter())
                        .filter(|word| word.seconds <= position)
                        .map(|word| {
                            (
                                word.start..word.end,
                                HighlightStyle {
                                    color: Some(cx.theme().primary),
                                    ..Default::default()
                                },
                            )
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let display_text = if text.is_empty() {
                    if synced {
                        "♪".to_owned()
                    } else {
                        " ".to_owned()
                    }
                } else {
                    text
                };
                let aria = if let Some(secs) = seconds {
                    format!(
                        "Seek to {}: {}",
                        duration_label(secs + offset),
                        display_text
                    )
                } else {
                    display_text.clone()
                };
                let focus = seconds.map(|_| {
                    this.collection_focus(
                        &format!("lyric-{}-{index}", this.page_revision),
                        super::super::scrolling::FocusTarget::Body(index),
                        window,
                        cx,
                    )
                });
                div()
                    .id(("lyric", index))
                    .w_full()
                    .px_8()
                    .py_3()
                    .rounded_2xl()
                    .min_h(px(if synced { 72. } else { 40. }))
                    .when(synced, |d| d.text_2xl().cursor_pointer())
                    .when(!synced, |d| d.text_lg())
                    .text_color(
                        if is_active && lines.get(index).is_none_or(|line| line.words.is_empty()) {
                            cx.theme().foreground
                        } else if is_active {
                            cx.theme().foreground.opacity(0.85)
                        } else {
                            cx.theme().muted_foreground.opacity(0.75)
                        },
                    )
                    .when(is_active, |d| d.font_weight(FontWeight::EXTRA_BOLD))
                    .when(!is_active, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when_some(focus, |d, focus| {
                        d.track_focus(&focus)
                            .tab_index(0)
                            .key_context("CollectionCard")
                            .role(gpui_kit::accesskit::Role::Button)
                            .aria_label(aria)
                            .focus(|d| d.bg(cx.theme().muted))
                    })
                    .child(StyledText::new(display_text).with_highlights(highlights))
                    .when_some(seconds, |d, seconds| {
                        d.on_action(cx.listener(move |this, _: &ActivateCollection, _, cx| {
                            this.seek_to(seconds + offset);
                            cx.notify();
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.seek_to(seconds + offset);
                            cx.notify();
                        }))
                    })
                    .into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
        })
        .flex_1()
        .min_h_0();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.render_lyric_tools(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(lyrics)
                    .child(Scrollbar::vertical(&self.lyrics_scroll)),
            )
            .into_any_element()
    }
}
