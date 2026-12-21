// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Local lyric editing and per-track display offsets.
use super::*;
use gpui_kit::component::input::TextareaState;
pub(super) struct Editor {
    pub document: mixdio_core::lyrics::file::Document,
    input: Entity<TextareaState>,
    pub dirty: bool,
    pub saving: bool,
    pub message: String,
    timed_lines: usize,
    _subscription: Subscription,
}
impl MusicApp {
    pub(in crate::ui) fn draft_dirty(&self) -> bool {
        self.metadata.as_ref().is_some_and(|e| e.dirty)
            || self.lyric_editor.as_ref().is_some_and(|e| e.dirty)
    }
    pub(in crate::ui) fn receive_lyrics(
        &mut self,
        document: mixdio_core::lyrics::file::Document,
        saved: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page != Page::LyricsEditor(document.song_id) {
            return;
        }
        // Never allow a stale ReadLyrics response to overwrite active unsaved edits or an in-flight save.
        if !saved
            && self
                .lyric_editor
                .as_ref()
                .is_some_and(|e| e.document.song_id == document.song_id && (e.dirty || e.saving))
        {
            return;
        }
        self.lyric_error = None;
        if saved {
            self.status = "Lyrics saved beside your music.".into();
        }
        let input = cx.new(|cx| {
            let mut input = TextareaState::new(window, cx);
            input.set_value(document.text.clone(), window, cx);
            input
        });
        let subscription = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(editor) = &mut this.lyric_editor
            {
                editor.dirty = input.read(cx).value().as_ref() != editor.document.text;
                editor.timed_lines = parse_lrc(input.read(cx).value().as_ref()).len();
                editor.message.clear();
                cx.notify();
            }
        });
        let timed_lines = parse_lrc(&document.text).len();
        self.lyric_editor = Some(Editor {
            document,
            timed_lines,
            input,
            dirty: false,
            saving: false,
            message: if saved {
                "Lyrics saved beside your music.".into()
            } else {
                String::new()
            },
            _subscription: subscription,
        });
    }
    pub(in crate::ui) fn lyric_offset(&self) -> f64 {
        self.queue
            .current()
            .and_then(|s| self.preferences.lyric_offsets.get(&s.path))
            .copied()
            .unwrap_or(0) as f64
            / 1000.
    }
    pub(in crate::ui) fn lyric_position(&self) -> f64 {
        self.position - self.lyric_offset()
    }
    fn shift_lyrics(&mut self, delta: i32, cx: &mut Context<Self>) {
        if let Some(song) = self.queue.current() {
            let offset = self
                .preferences
                .lyric_offsets
                .entry(song.path.clone())
                .or_default();
            *offset = offset.saturating_add(delta).clamp(-10_000, 10_000);
            self.persist_modes();
            self.lyric_index = None;
            cx.notify();
        }
    }
    pub(in crate::ui) fn render_lyric_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let song_id = self.queue.current().map(|s| s.id);
        div()
            .flex_shrink_0()
            .px_8()
            .pb_3()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                Button::new("edit-local-lyrics")
                    .ghost()
                    .small()
                    .rounded_full()
                    .label("Edit lyrics")
                    .disabled(song_id.is_none())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(id) = song_id {
                            this.navigate(Page::LyricsEditor(id), window, cx);
                        }
                    })),
            )
            .when(!self.lyric_lines.is_empty(), |d| {
                d.child(
                    div()
                        .p(px(2.))
                        .rounded_full()
                        .bg(palette.pill)
                        .border_1()
                        .border_color(palette.hairline)
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("lyrics-earlier")
                                .ghost()
                                .small()
                                .rounded_full()
                                .label("−")
                                .accessibility_label("Show lyrics 100 milliseconds earlier")
                                .tooltip("Show lyrics 100 ms earlier")
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.shift_lyrics(-100, cx)),
                                ),
                        )
                        .child(
                            Button::new("lyrics-offset-reset")
                                .ghost()
                                .small()
                                .rounded_full()
                                .child(
                                    div()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_xs()
                                        .child(format!("{:+.1} s", self.lyric_offset())),
                                )
                                .tooltip("Lyric delay · click to reset")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(song) = this.queue.current() {
                                        this.preferences.lyric_offsets.remove(&song.path);
                                        this.persist_modes();
                                        this.lyric_index = None;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Button::new("lyrics-later")
                                .ghost()
                                .small()
                                .rounded_full()
                                .label("+")
                                .accessibility_label("Show lyrics 100 milliseconds later")
                                .tooltip("Show lyrics 100 ms later")
                                .on_click(cx.listener(|this, _, _, cx| this.shift_lyrics(100, cx))),
                        ),
                )
                .child(div().flex_1())
                .child(
                    Button::new("follow-lyrics")
                        .ghost()
                        .small()
                        .rounded_full()
                        .label(if self.lyric_follow {
                            "Following lyrics"
                        } else {
                            "Resume following"
                        })
                        .selected(self.lyric_follow)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.lyric_follow = !this.lyric_follow;
                            if this.lyric_follow
                                && let Some(index) = this.lyric_index
                            {
                                this.lyrics_scroll.scroll_to_reveal_item(index);
                            }
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }
    pub(in crate::ui) fn render_lyric_editor(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.studio_palette();
        let Some(editor) = &self.lyric_editor else {
            if let Some(error) = &self.lyric_error {
                let song_id = match self.page {
                    Page::LyricsEditor(id) => Some(id),
                    _ => None,
                };
                return div()
                    .px_8()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child("Could not open local lyrics"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(error.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .when_some(song_id, |d, id| {
                                d.child(
                                    Button::new("retry-lyrics-load")
                                        .primary()
                                        .rounded_full()
                                        .small()
                                        .label("Retry")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.lyric_error = None;
                                            this.send_library(LibraryCommand::ReadLyrics(id));
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(
                                Button::new("lyrics-error-back")
                                    .rounded_full()
                                    .small()
                                    .label("Back")
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.go_back(window, cx)),
                                    ),
                            ),
                    )
                    .into_any_element();
            }
            return div()
                .px_8()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Opening local lyrics…")
                .into_any_element();
        };
        let count = editor.timed_lines;
        let height = (f32::from(window.viewport_size().height) - 440.).clamp(200., 360.);
        let save = Button::new("save-local-lyrics")
            .primary()
            .small()
            .rounded_full()
            .px_4()
            .label(if editor.saving {
                "Saving…"
            } else {
                "Save lyrics"
            })
            .disabled(editor.saving || !editor.dirty)
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(editor) = &mut this.lyric_editor {
                    let mut document = editor.document.clone();
                    document.text = editor.input.read(cx).value().to_string();
                    editor.saving = true;
                    this.send_library(LibraryCommand::SaveLyrics(document));
                    cx.notify();
                }
            }));
        let reopen = Button::new("revert-local-lyrics")
            .small()
            .rounded_full()
            .label("Reopen file")
            .disabled(editor.saving)
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(editor) = &this.lyric_editor {
                    this.send_library(LibraryCommand::ReadLyrics(editor.document.song_id));
                    cx.notify();
                }
            }));
        let actions = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .items_center()
            .child(save)
            .child(reopen)
            .child(
                div()
                    .px_3()
                    .py(px(2.))
                    .rounded_full()
                    .bg(palette.pill)
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(if count > 0 {
                        format!("{count} timed lines")
                    } else {
                        "Plain lyrics".into()
                    }),
            );
        div()
            .id("lyric-editor")
            .flex_1()
            .min_h_0()
            .px_8()
            .pb_8()
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .max_w(px(860.))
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
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(editor.document.path.display().to_string()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Edit plain text, LRC timestamps, enhanced LRC word timing, or TTML. Saving changes this lyric sidecar only."),
                    )
                    .child(actions)
                    .when(!editor.message.is_empty(), |d| {
                        d.child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.emerald)
                                .child(editor.message.clone()),
                        )
                    })
                    .child(
                        inputs::paragraph(&editor.input, height)
                            .aria_label("Local lyric text")
                            .disabled(editor.saving),
                    ),
            )
            .track_scroll(&self.page_scroll)
            .vertical_scrollbar(&self.page_scroll)
            .into_any_element()
    }
}
