// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Desktop composition. Feature views live in sibling modules.

mod filters;
mod folders;
mod fullscreen;
mod header;
mod home;
mod library;
mod lyrics;
mod metadata;
mod overlays;
mod player;
mod rows;
mod settings;
mod sidebar;

use super::*;

impl Render for MusicApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.gallery_columns = ((f32::from(window.viewport_size().width) - 272.) / 192.)
            .floor()
            .clamp(3., 6.) as usize;
        let overlay = self.render_overlay(window, cx);
        let (chrome, immersive) = if self.immersive {
            (
                None,
                self.render_fullscreen(window, cx).map(|content| {
                    motion::enter(
                        div().flex_1().min_h_0().flex().flex_col().child(content),
                        "fullscreen-enter",
                        self.preferences.reduce_motion,
                    )
                }),
            )
        } else {
            let header = self.render_header(cx);
            let content = self.render_content(window, cx);
            let content = div().flex_1().min_h_0().flex().flex_col().child(content);
            let content = motion::enter(
                content,
                ("page-enter", self.page_revision),
                self.preferences.reduce_motion,
            );
            let sidebar = self.render_sidebar(window, cx);
            let player = self.render_player(cx);
            let chrome = div().flex_1().min_h_0().flex().child(sidebar).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(player)
                    .child(header)
                    .child(content)
                    .child(
                        div()
                            .px_6()
                            .py_2()
                            .border_t_1()
                            .border_color(cx.theme().border)
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(self.status.clone()),
                            )
                            .when(self.scanning, |d| {
                                d.child(
                                    Button::new("status-cancel-scan")
                                        .ghost()
                                        .small()
                                        .label("Cancel")
                                        .on_click(cx.listener(|this, _, _, _| {
                                            this.library.cancel.store(true, Ordering::Relaxed)
                                        })),
                                )
                            })
                            .when(!self.warnings.is_empty(), |d| {
                                d.child(
                                    Button::new("show-warnings")
                                        .ghost()
                                        .small()
                                        .label("View warnings")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.navigate(Page::Folders, window, cx)
                                        })),
                                )
                            }),
                    ),
            );
            (Some(chrome), None)
        };

        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_sm()
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                if this.overlay.is_none() {
                    window.focus(&this.focus, cx);
                }
            }))
            .on_scroll_wheel(cx.listener(|this, _, window, cx| {
                if this.overlay.is_none()
                    && window.focused(cx).is_some_and(|focus| {
                        window.is_action_available_in(&ActivateCollection, &focus)
                    })
                {
                    window.focus(&this.focus, cx);
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.overlay.is_none()
                    && event.keystroke.key == "space"
                    && !event.keystroke.modifiers.modified()
                    && window.focused(cx).as_ref() == Some(&this.focus)
                {
                    this.toggle();
                    this.rebuild();
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .key_context(if self.overlay.is_some() {
                "PlayerModal"
            } else {
                "Player"
            })
            .on_action(cx.listener(|this, _: &PageUp, window, cx| {
                this.keyboard_scroll(-1., false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PageDown, window, cx| {
                this.keyboard_scroll(1., false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ScrollTop, window, cx| {
                this.keyboard_scroll(-1., true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ScrollBottom, window, cx| {
                this.keyboard_scroll(1., true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &TogglePlayback, _, cx| {
                this.toggle();
                this.rebuild();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NextTrack, _, cx| {
                this.next();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &PreviousTrack, _, cx| {
                this.previous();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &VolumeUp, window, cx| {
                this.set_volume(this.preferences.volume + 0.05, window, cx)
            }))
            .on_action(cx.listener(|this, _: &VolumeDown, window, cx| {
                this.set_volume(this.preferences.volume - 0.05, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Mute, _, cx| this.mute(cx)))
            .on_action(cx.listener(|this, _: &SeekForward, _, cx| {
                this.seek_to(this.position + 10.);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SeekBackward, _, cx| {
                this.seek_to(this.position - 10.);
                cx.notify();
            }))
            .on_action(
                cx.listener(|this, _: &ShowQueue, window, cx| {
                    this.navigate(Page::Queue, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &ShowLyrics, window, cx| {
                this.navigate(Page::Lyrics, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Fullscreen, window, cx| this.fullscreen(window, cx)))
            .on_action(cx.listener(|this, _: &Back, window, cx| {
                this.go_back(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                if this.metadata_busy() {
                    return;
                }
                this.navigate(Page::Search, window, cx);
                if this.page == Page::Search {
                    this.search.update(cx, |input, cx| input.focus(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.overlay.is_some() {
                    this.close_overlay(window, cx);
                    return;
                }
                if this.immersive {
                    this.fullscreen(window, cx);
                }
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .children(chrome)
            .children(immersive)
            .children(overlay)
    }
}
