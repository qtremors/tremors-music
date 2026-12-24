// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Desktop composition: a full-height sidebar, the page, an optional side panel, and a dock that
//! floats over the page.

mod checkup;
mod filters;
mod folders;
mod fullscreen;
mod header;
mod home;
mod library;
mod listening;
mod lyrics;
mod metadata;
mod overlays;
mod player;
mod rows;
mod settings;
mod sidebar;
mod smart_mix;
mod view_options;

use super::{panels::show, *};

/// Height of a track in the side panel's queue.
const DRAWER_ROW: f32 = 54.;

impl MusicApp {
    fn render_drawer_track(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(song) = self.queue.get(index) else {
            return div().into_any_element();
        };
        let palette = self.studio_palette();
        let is_playing = self.queue.current_index() == Some(index);
        let place = Place {
            queue_index: Some(index),
            playlist: None,
        };
        let menu = self.track_menu(song, place, false, cx);
        let drag = Drag {
            target: Target::Track(Arc::clone(song), place),
            title: song.title.clone().into(),
            count: 1,
        };
        let group = SharedString::from(format!("drawer-q-{index}"));
        let mark = cx.theme().primary;
        div()
            .id(("drawer-q-item", index))
            .group(group.clone())
            .w_full()
            .h(px(DRAWER_ROW))
            .px_2()
            .rounded_xl()
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_3()
            .when(is_playing, |d| d.bg(cx.theme().primary.opacity(0.15)))
            .when(!is_playing, |d| d.hover(|h| h.bg(palette.card_high)))
            .child(cover_element(song.cover.clone(), 38., cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .font_weight(if is_playing {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .when(is_playing, |d| d.text_color(cx.theme().primary))
                            .child(song.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(song.artist.clone()),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .w(px(40.))
                    .flex()
                    .justify_end()
                    .items_center()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        div()
                            .group_hover(group.clone(), |d| d.invisible())
                            .child(duration_label(song.duration)),
                    )
                    .child(
                        rows::apart(div())
                            .absolute()
                            .right_0()
                            .invisible()
                            .group_hover(group, |d| d.visible())
                            .child(
                                Button::new(("drawer-remove", index))
                                    .ghost()
                                    .small()
                                    .rounded_full()
                                    .icon(Icon::new(IconName::X).size_3())
                                    .accessibility_label(format!(
                                        "Remove {} from the queue",
                                        song.title
                                    ))
                                    .tooltip("Remove from queue")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_from_queue(&[index]);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .on_drag(drag, Drag::preview)
            .drag_over::<Drag>(move |row, _, _, _| row.bg(mark.opacity(0.3)))
            .on_drop(cx.listener(move |this, drag: &Drag, _, cx| {
                this.drop_on_queue(drag, Some(index));
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.queue.select(index);
                this.load_current();
                this.queue_changed();
                cx.notify();
            }))
            .context_menu(menu)
            .into_any_element()
    }

    pub(in crate::ui) fn render_right_drawer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(mode) = self.right_drawer else {
            return div().into_any_element();
        };
        let palette = self.studio_palette();
        let active_tint = self.active_artwork_tint(cx);
        let light = self.preferences.light_theme;

        let header = div()
            .h(px(60.))
            .px_4()
            .flex_shrink_0()
            .border_b_1()
            .border_color(palette.hairline)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .p(px(3.))
                    .rounded_full()
                    .bg(palette.pill)
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("drawer-tab-queue")
                            .small()
                            .rounded_full()
                            .label("Up Next")
                            .selected(mode == RightDrawer::Queue)
                            .when(mode == RightDrawer::Queue, |b| b.primary())
                            .when(mode != RightDrawer::Queue, |b| b.ghost())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.right_drawer = Some(RightDrawer::Queue);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("drawer-tab-lyrics")
                            .small()
                            .rounded_full()
                            .label("Lyrics")
                            .selected(mode == RightDrawer::Lyrics)
                            .when(mode == RightDrawer::Lyrics, |b| b.primary())
                            .when(mode != RightDrawer::Lyrics, |b| b.ghost())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.right_drawer = Some(RightDrawer::Lyrics);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("drawer-expand")
                            .ghost()
                            .small()
                            .rounded_full()
                            .icon(Icon::new(IconName::Maximize).size_3())
                            .accessibility_label("Open full view")
                            .tooltip("Open full page")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let target = match mode {
                                    RightDrawer::Queue => Page::Queue,
                                    RightDrawer::Lyrics => Page::Lyrics,
                                };
                                this.right_drawer = None;
                                this.navigate(target, window, cx);
                            })),
                    )
                    .child(
                        Button::new("drawer-close")
                            .ghost()
                            .small()
                            .rounded_full()
                            .icon(Icon::new(IconName::X).size_4())
                            .accessibility_label("Close side panel")
                            .tooltip("Close · Esc")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.right_drawer = None;
                                cx.notify();
                            })),
                    ),
            );

        let body: AnyElement = match mode {
            RightDrawer::Queue => {
                let current_idx = self.queue.current_index();
                let mut list_col = div()
                    .flex_1()
                    .min_h_0()
                    .p_4()
                    .pb_0()
                    .flex()
                    .flex_col()
                    .gap_3();

                if let Some(song) = self.queue.current().cloned() {
                    let mut now_card = div()
                        .p_3()
                        .rounded_2xl()
                        .border_1()
                        .border_color(palette.hairline)
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(cover_element(song.cover.clone(), 48., cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(cx.theme().primary)
                                        .child("NOW PLAYING"),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .child(song.title.clone()),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(song.artist.clone()),
                                ),
                        );
                    if let Some(tint) = active_tint {
                        now_card = now_card.bg(linear_gradient(
                            135.,
                            linear_color_stop(tint.opacity(if light { 0.14 } else { 0.22 }), 0.0),
                            linear_color_stop(palette.card_high, 1.0),
                        ));
                    } else {
                        now_card = now_card.bg(palette.card_high);
                    }
                    list_col = list_col.child(now_card);
                }

                if self.queue.is_empty() {
                    list_col = list_col.child(
                        div()
                            .py_12()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(IconName::ListMusic)
                                    .size_8()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Queue is empty"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_center()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Play something, or drag tracks and albums here."),
                            ),
                    );
                } else {
                    let up_next_header = div()
                        .pt_1()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("UP NEXT · {}", self.queue_remaining())),
                        )
                        .child(self.queue_menu("drawer-queue-menu", cx));
                    list_col = list_col.child(up_next_header);

                    // The current track is shown above, and played ones stay on the queue page.
                    let first = current_idx.map_or(0, |index| index + 1);
                    if self.drawer_position != current_idx {
                        self.drawer_position = current_idx;
                        self.drawer_queue_scroll
                            .scroll_to_item(0, ScrollStrategy::Top);
                    }
                    let left = self.queue.len().saturating_sub(first);
                    // Blank rows let the last track scroll clear of the dock.
                    let ending = (columns::DOCK_SPACE / DRAWER_ROW).ceil() as usize;
                    let view = cx.entity().downgrade();
                    let items = uniform_list("drawer-queue", left + ending, move |range, _, cx| {
                        view.update(cx, |this, cx| {
                            range
                                .map(|index| {
                                    if index < left {
                                        this.render_drawer_track(first + index, cx)
                                    } else {
                                        div().h(px(DRAWER_ROW)).into_any_element()
                                    }
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                    })
                    .track_scroll(&self.drawer_queue_scroll)
                    .size_full();
                    list_col = list_col.child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(items)
                            .child(Scrollbar::vertical(&self.drawer_queue_scroll)),
                    );
                }
                // Anything dropped beside a track goes to the end.
                list_col
                    .on_drop(cx.listener(|this, drag: &Drag, _, cx| {
                        this.drop_on_queue(drag, None);
                        cx.notify();
                    }))
                    .into_any_element()
            }
            RightDrawer::Lyrics => {
                let synced = !self.lyric_lines.is_empty();
                let mut col = div()
                    .id("drawer-lyrics-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_5()
                    .pb(px(columns::DOCK_SPACE + 16.))
                    .flex()
                    .flex_col()
                    .gap_3();

                if !synced && self.lyric_plain_lines.is_empty() {
                    col = col.child(
                        div()
                            .py_12()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(IconName::Mic)
                                    .size_8()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("No lyrics for this track"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_center()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Place a matching .lrc, .ttml, or .txt file beside your audio track."),
                            ),
                    );
                } else if synced {
                    let active = active_line(&self.lyric_lines, self.lyric_position());
                    let offset = self.lyric_offset();
                    let lines = self.lyric_lines.clone();
                    for (idx, line) in lines.iter().enumerate() {
                        let is_active = active == Some(idx);
                        let secs = line.seconds;
                        let text = if line.text.is_empty() {
                            "♪".to_owned()
                        } else {
                            line.text.clone()
                        };
                        col = col.child(
                            div()
                                .id(("drawer-lyric-line", idx))
                                .cursor_pointer()
                                .rounded_xl()
                                .px_2()
                                .py_1()
                                .text_base()
                                .when(is_active, |d| {
                                    d.font_weight(FontWeight::EXTRA_BOLD)
                                        .text_color(cx.theme().foreground)
                                        .bg(cx.theme().primary.opacity(0.14))
                                })
                                .when(!is_active, |d| {
                                    d.font_weight(FontWeight::MEDIUM)
                                        .text_color(cx.theme().muted_foreground)
                                        .hover(|h| h.text_color(cx.theme().foreground))
                                })
                                .child(text)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.seek_to(secs + offset);
                                    cx.notify();
                                })),
                        );
                    }
                } else {
                    for line in self.lyric_plain_lines.iter() {
                        col = col.child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().foreground.opacity(0.88))
                                .child(if line.is_empty() {
                                    " ".to_owned()
                                } else {
                                    line.clone()
                                }),
                        );
                    }
                }
                col.track_scroll(&self.drawer_scroll)
                    .vertical_scrollbar(&self.drawer_scroll)
                    .into_any_element()
            }
        };

        div()
            .size_full()
            .bg(palette.card)
            .border_l_1()
            .border_color(palette.hairline)
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .into_any_element()
    }

    pub(in crate::ui) fn render_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let header = self.render_header(window, cx);
        let content = self.render_content(window, cx);
        let content = motion::enter(
            div().flex_1().min_h_0().flex().flex_col().child(content),
            ("page-enter", self.page_revision),
            self.preferences.reduce_motion,
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .child(header)
            .child(content)
            .into_any_element()
    }

    /// Progress, results, and errors float above the dock instead of moving the page.
    fn render_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let busy = self.scanning || self.rg_progress.is_some();
        let worth_showing = !self.status.is_empty()
            && self.status != "Your library is ready."
            && self.status != "Add a music folder to get started.";
        let notice = busy || !self.warnings.is_empty() || worth_showing;
        let choosing = self.selection_bar_shown();
        if !notice && !choosing {
            return None;
        }
        let palette = self.studio_palette();
        let bar = choosing.then(|| self.render_selection_bar(cx));
        let notice = notice.then(|| {
            div()
                .occlude()
                .max_w(px(620.))
                .min_w_0()
                .pl_4()
                .pr_2()
                .py_1()
                .min_h(px(40.))
                .rounded_xl()
                .bg(palette.card_high)
                .border_1()
                .border_color(palette.outline)
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .child(self.status.clone()),
                )
                .when(busy, |d| {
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
                            .label(count_label(self.warnings.len(), "warning"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.navigate(Page::Folders, window, cx)
                            })),
                    )
                })
                .when(self.can_undo_notice(), |d| {
                    d.child(
                        Button::new("undo-notice")
                            .ghost()
                            .small()
                            .label("Undo")
                            .tooltip("Undo · Ctrl+Z")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.undo_last();
                                cx.notify();
                            })),
                    )
                })
                .when(!busy && !self.status.is_empty(), |d| {
                    d.child(
                        Button::new("dismiss-status")
                            .ghost()
                            .small()
                            .icon(Icon::new(IconName::X).size_3())
                            .accessibility_label("Dismiss notice")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.status.clear();
                                cx.notify();
                            })),
                    )
                })
        });
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(columns::DOCK_SPACE))
                .px_4()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .children(notice)
                .children(bar)
                .into_any_element(),
        )
    }

    /// The window without fullscreen: the sidebar, then the page and side panel with the dock
    /// floating over both.
    fn render_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let side = |width: f32| {
            StyleRefinement::default()
                .w(px(width))
                .h_full()
                .flex_shrink_0()
        };
        // A list draws here, so that its entries can be reused one by one.
        let page = if self.page_has_cells() {
            self.panels.hide(&[&self.panels.page], cx);
            let page = self.render_page(window, cx);
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(page)
                .into_any_element()
        } else {
            self.clear_cells(cx);
            let style = StyleRefinement::default().flex_1().min_w_0().h_full();
            show(&self.panels.page, style, window)
        };
        let (dock_right, dock_width) = self.dock_frame(window);
        let dock = StyleRefinement::default()
            .w(px(dock_width))
            .h(px(columns::DOCK_SPACE));
        let panels = &self.panels;
        let workspace = div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(show(&panels.sidebar, side(columns::SIDEBAR_WIDTH), window))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .child(page)
                    .when(self.right_drawer.is_some(), |d| {
                        d.child(show(&panels.drawer, side(columns::DRAWER_WIDTH), window))
                    })
                    .children(self.render_notice(cx))
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .right(px(dock_right))
                            .child(show(&panels.dock, dock, window)),
                    ),
            );
        if self.right_drawer.is_none() {
            self.panels.hide(&[&self.panels.drawer], cx);
        }
        self.panels.hide(&[&self.panels.fullscreen], cx);
        workspace
    }
}

impl MusicApp {
    /// Keyboard control of playback, which works in the main window and the mini player.
    pub(in crate::ui) fn playback_actions<E: InteractiveElement>(
        element: E,
        cx: &mut Context<Self>,
    ) -> E {
        element
            .on_action(cx.listener(|this, _: &ToggleShuffle, _, cx| this.toggle_shuffle(cx)))
            .on_action(cx.listener(|this, _: &CycleRepeat, _, cx| this.cycle_repeat(cx)))
            .on_action(cx.listener(|this, _: &FavoriteCurrent, _, cx| {
                if let Some(song) = this.queue.current().cloned()
                    && let Some(ids) = this.library_ids(&[song])
                {
                    for id in ids {
                        this.send_library(LibraryCommand::Favorite(id));
                    }
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &TogglePlayback, _, cx| {
                this.toggle();
                this.queue_changed();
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
                let next = (this.preferences.volume + 0.05).min(1.);
                this.set_volume(next, window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &VolumeDown, window, cx| {
                let next = (this.preferences.volume - 0.05).max(0.);
                this.set_volume(next, window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Mute, _, cx| this.mute(cx)))
            .on_action(cx.listener(|this, _: &SeekForward, _, cx| {
                this.seek_to((this.position + 10.).min(this.duration));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SeekBackward, _, cx| {
                this.seek_to((this.position - 10.).max(0.));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &MiniPlayerMode, window, cx| {
                this.toggle_mini_player(window, cx)
            }))
    }
}

impl Render for MusicApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.right_drawer != Some(RightDrawer::Queue) {
            // Reopening the panel starts at the playing track.
            self.drawer_position = None;
        }
        covers::begin_frame(cx.entity_id(), cx);
        self.sync_window_title(window);
        let overlay = self.render_overlay(window, cx);
        let content = if self.immersive {
            let panels = &self.panels;
            panels.hide(
                &[&panels.sidebar, &panels.page, &panels.drawer, &panels.dock],
                cx,
            );
            let fullscreen = show(
                &panels.fullscreen,
                StyleRefinement::default().size_full(),
                window,
            );
            self.clear_cells(cx);
            div().flex_1().min_h_0().child(fullscreen)
        } else {
            self.render_workspace(window, cx)
        };

        Self::playback_actions(div(), cx)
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
                // Buttons and fields keep these keys for themselves while they have the focus.
                if this.overlay.is_some()
                    || event.keystroke.modifiers.modified()
                    || window.focused(cx).as_ref() != Some(&this.focus)
                {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "space" => {
                        this.toggle();
                        this.queue_changed();
                    }
                    "enter" => this.activate_cursor(window, cx),
                    "delete" => this.remove_selected(),
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| {
                    if this.overlay.is_none() {
                        this.go_back(window, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, window, cx| {
                    if this.overlay.is_none() {
                        this.go_forward(window, cx);
                    }
                }),
            )
            .drag_over::<ExternalPaths>(|root, _, _, _| root.opacity(0.6))
            .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| {
                this.drop_files(files.paths());
                cx.notify();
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
            .on_action(
                cx.listener(|this, _: &MoveUp, window, cx| this.arrow(-1, 0, false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &MoveDown, window, cx| this.arrow(1, 0, false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &MoveLeft, window, cx| this.arrow(0, -1, false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &MoveRight, window, cx| this.arrow(0, 1, false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ExtendUp, window, cx| this.arrow(-1, 0, true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ExtendDown, window, cx| this.arrow(1, 0, true, window, cx)),
            )
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| this.select_all(cx)))
            .on_action(cx.listener(|this, _: &FilterPage, window, cx| this.open_filter(window, cx)))
            .on_action(
                cx.listener(|this, _: &NewPlaylist, window, cx| this.new_playlist(window, cx)),
            )
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.navigate(Page::Settings, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Forward, window, cx| this.go_forward(window, cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                if !matches!(
                    this.page,
                    Page::Metadata(_) | Page::BatchMetadata(_) | Page::LyricsEditor(_)
                ) {
                    this.search.update(cx, |input, cx| input.focus(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &ShowQueue, _, cx| {
                this.right_drawer = if this.right_drawer == Some(RightDrawer::Queue) {
                    None
                } else {
                    Some(RightDrawer::Queue)
                };
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ShowLyrics, _, cx| {
                this.right_drawer = if this.right_drawer == Some(RightDrawer::Lyrics) {
                    None
                } else {
                    Some(RightDrawer::Lyrics)
                };
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Fullscreen, window, cx| {
                this.fullscreen(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Undo, _, cx| {
                this.undo_last();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ShowShortcuts, window, cx| {
                this.open_overlay(Overlay::Shortcuts, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Back, window, cx| {
                this.go_back(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.overlay.is_some() {
                    this.close_overlay(window, cx);
                } else if this.immersive {
                    this.fullscreen(window, cx);
                } else if this.filter_open {
                    this.close_filter(window, cx);
                } else if window.focused(cx).as_ref() != Some(&this.focus) {
                    // Leave a field or button before anything closes.
                    window.focus(&this.focus, cx);
                } else if this.selection.choosing || this.selection.len() > 0 {
                    this.selection.clear();
                } else if this.right_drawer.is_some() {
                    this.right_drawer = None;
                }
                cx.notify();
            }))
            .child(content)
            .children(overlay)
    }
}
