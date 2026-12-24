// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Layout, order, and column menus shared by every page that lists music, and column headings
//! that sort when clicked.

use super::*;

fn layout_icon(layout: Layout) -> IconName {
    match layout {
        Layout::LargeGrid => IconName::Grid2x2,
        Layout::Grid => IconName::LayoutGrid,
        Layout::SmallGrid => IconName::Grid3x3,
        Layout::List => IconName::LayoutList,
        Layout::Compact => IconName::Rows4,
    }
}

impl MusicApp {
    /// Order and layout controls for the current page, if it lists anything.
    pub(in crate::ui) fn render_view_options(&self, cx: &mut Context<Self>) -> Option<Div> {
        let kind = self.view_kind()?;
        if self.listed().is_empty() && self.filter.is_empty() {
            return None;
        }
        let view = self.view();
        let mut options = div().flex().flex_shrink_0().items_center().gap_2();
        // The search page is a filter already.
        if kind != ViewKind::Search {
            options = options.child(self.filter_control(cx));
        }
        if !kind.sorts().is_empty() {
            options = options.child(self.sort_menu(kind, view, cx));
        }
        Some(options.child(self.layout_menu(kind, view, cx)))
    }

    fn filter_control(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.filter_open {
            return Button::new("open-filter")
                .small()
                .rounded_full()
                .icon(Icon::new(IconName::ListFilter).size_4())
                .accessibility_label("Filter this page")
                .tooltip("Filter this page · Ctrl+F")
                .on_click(cx.listener(|this, _, window, cx| this.open_filter(window, cx)))
                .into_any_element();
        }
        div()
            .w(px(200.))
            .flex()
            .items_center()
            .gap_1()
            .child(
                div().flex_1().min_w_0().child(
                    inputs::search(&self.filter_input)
                        .min_h(px(30.))
                        .max_h(px(30.))
                        .py(px(2.)),
                ),
            )
            .child(
                Button::new("close-filter")
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(Icon::new(IconName::X).size_3())
                    .accessibility_label("Clear filter")
                    .tooltip("Clear filter · Esc")
                    .on_click(cx.listener(|this, _, window, cx| this.close_filter(window, cx))),
            )
            .into_any_element()
    }

    /// Type to narrow the current page. Pages without a list search the library instead.
    pub(in crate::ui) fn open_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let listing = self
            .view_kind()
            .is_some_and(|kind| kind != ViewKind::Search)
            && !(self.listed().is_empty() && self.filter.is_empty())
            && !self.immersive;
        let input = if listing {
            self.filter_open = true;
            &self.filter_input
        } else {
            &self.search
        };
        input
            .clone()
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub(in crate::ui) fn close_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_open = false;
        if !self.filter.is_empty() {
            self.filter.clear();
            self.filter_input
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.rebuild();
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn sort_menu(
        &self,
        kind: ViewKind,
        view: PageView,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let app = cx.entity().downgrade();
        let icon = if view.descending {
            IconName::ArrowDown
        } else {
            IconName::ArrowUp
        };
        Button::new("sort")
            .small()
            .rounded_full()
            .label(kind.sort_label(view.sort))
            .icon(Icon::new(icon).size_3())
            .accessibility_label(format!("Sorted by {}", kind.sort_label(view.sort)))
            .tooltip("Sort")
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                for key in kind.sorts() {
                    let app = app.clone();
                    let key = *key;
                    menu = menu.item(
                        PopupMenuItem::new(kind.sort_label(key))
                            .checked(view.sort == key)
                            .on_click(move |_, _, cx| {
                                let _ = app.update(cx, |this, cx| {
                                    this.change_view(cx, |view| {
                                        if view.sort != key {
                                            view.sort_by(key);
                                        }
                                    });
                                });
                            }),
                    );
                }
                menu = menu.separator();
                let (ascending, descending) = kind.directions(view.sort);
                for (label, down) in [(ascending, false), (descending, true)] {
                    let app = app.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(view.descending == down)
                            .on_click(move |_, _, cx| {
                                let _ = app.update(cx, |this, cx| {
                                    this.change_view(cx, |view| view.descending = down);
                                });
                            }),
                    );
                }
                menu.scrollable(true).max_h(px(440.))
            })
    }

    fn layout_menu(
        &self,
        kind: ViewKind,
        view: PageView,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let app = cx.entity().downgrade();
        let columns = self.preferences.columns.clone();
        let show_columns = !kind.lists_collections()
            && !view.layout.is_grid()
            && !matches!(kind, ViewKind::Search);
        Button::new("layout")
            .small()
            .rounded_full()
            .icon(Icon::new(layout_icon(view.layout)).size_4())
            .accessibility_label(format!("Layout: {}", view.layout.label()))
            .tooltip("Layout")
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                for layout in Layout::ALL {
                    let app = app.clone();
                    menu = menu.item(
                        PopupMenuItem::new(layout.label())
                            .checked(view.layout == layout)
                            .on_click(move |_, _, cx| {
                                let _ = app.update(cx, |this, cx| {
                                    this.change_view(cx, |view| view.layout = layout);
                                });
                            }),
                    );
                }
                if show_columns {
                    menu = menu.separator().label("Columns");
                    for column in Column::ALL {
                        let app = app.clone();
                        let shown = columns.contains(&column);
                        menu =
                            menu.item(PopupMenuItem::new(column.label()).checked(shown).on_click(
                                move |_, _, cx| {
                                    let _ = app.update(cx, |this, cx| {
                                        let columns = &mut this.preferences.columns;
                                        columns.retain(|other| *other != column);
                                        if !shown {
                                            columns.push(column);
                                            columns.sort_unstable();
                                        }
                                        this.save_preferences_soon();
                                        cx.notify();
                                    });
                                },
                            ));
                    }
                }
                menu.scrollable(true).max_h(px(440.))
            })
    }

    /// Heading of a list column. Clicking sorts by it, and clicking again reverses the order.
    pub(in crate::ui) fn column_heading(
        &self,
        label: &'static str,
        key: Option<SortKey>,
        right: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let view = self.view();
        let key = key.filter(|key| {
            self.view_kind()
                .is_some_and(|kind| kind.sorts().contains(key))
        });
        let active = key.is_some() && key == Some(view.sort);
        div()
            .id(SharedString::from(format!("heading-{label}")))
            .h_full()
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .when(right, |d| d.justify_end())
            .when(active, |d| d.text_color(cx.theme().foreground))
            .child(div().truncate().child(label))
            .when(active, |d| {
                d.child(
                    Icon::new(if view.descending {
                        IconName::ArrowDown
                    } else {
                        IconName::ArrowUp
                    })
                    .size_3()
                    .flex_shrink_0(),
                )
            })
            .when_some(key, |d, key| {
                d.cursor_pointer()
                    .hover(|d| d.text_color(cx.theme().foreground))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_view(cx, |view| view.sort_by(key));
                    }))
            })
    }
}
