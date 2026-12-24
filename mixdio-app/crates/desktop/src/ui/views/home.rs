// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Artwork shelves derived exclusively from the local collection.

use super::*;

/// Shelves this close to the visible part of the page are ready before they scroll into it.
const READY: Pixels = px(480.);

/// The cards of a shelf worth building: those in view and a few beside them.
fn near(scroll: &ScrollHandle, step: f32, columns: usize) -> std::ops::Range<usize> {
    let width = f32::from(scroll.bounds().size.width);
    let first = (f32::from(-scroll.offset().x).max(0.) / step) as usize;
    // Unknown until it was drawn once.
    let shown = if width > 0. {
        (width / step).ceil() as usize
    } else {
        columns
    };
    first.saturating_sub(2)..first + shown + 3
}

impl MusicApp {
    /// The height of a part of the page that is too far from view to be worth building.
    fn far_away(&self, item: usize) -> Option<Pixels> {
        let view = self.page_scroll.bounds();
        let part = self.page_scroll.bounds_for_item(item)?;
        let top = part.top() + self.page_scroll.offset().y;
        let far = top > view.bottom() + READY || top + part.size.height < view.top() - READY;
        (far && part.size.height > px(0.)).then_some(part.size.height)
    }

    pub(in crate::ui) fn render_home(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.studio_palette();
        let grid = self.grid(window, Layout::Grid);
        let card_width = grid.cell;
        let mut body = div()
            .id("home-content")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .px_6()
            .pb(px(columns::DOCK_SPACE + 16.))
            .flex()
            .flex_col()
            .gap_7();
        let hires_count = self.snapshot.overview.hires;
        let hires_sub = if hires_count > 0 {
            format!("{hires_count} hi-res masters")
        } else {
            "24-bit, >48 kHz & DSD".into()
        };
        let fav_count = self.snapshot.overview.favorites;
        let fav_sub = if fav_count > 0 {
            count_label(fav_count, "favorite")
        } else {
            "Your starred tracks".into()
        };
        let mut quick_cards: Vec<AnyElement> = Vec::new();
        for (label, subtitle, page, icon, badge_bg, badge_fg) in [
            (
                "Hi-Res Audio",
                hires_sub,
                Page::SmartPlaylist("builtin:hires".into()),
                IconName::AudioLines,
                palette.gold_bg,
                palette.gold,
            ),
            (
                "Favorites",
                fav_sub,
                Page::Favorites,
                IconName::Heart,
                cx.theme().primary.opacity(0.16),
                cx.theme().primary,
            ),
            (
                "Recently played",
                "What you heard lately".into(),
                Page::RecentlyPlayed,
                IconName::Clock,
                palette.emerald_bg,
                palette.emerald,
            ),
            (
                "Most played",
                "Your heavy rotation".into(),
                Page::MostPlayed,
                IconName::TrendingUp,
                palette.pill,
                cx.theme().foreground,
            ),
        ] {
            let focus = self.collection_focus(
                &format!("home-quick-{label}"),
                scrolling::FocusTarget::Body(0),
                window,
                cx,
            );
            let keyboard_page = page.clone();
            quick_cards.push(
                div()
                    .id(SharedString::from(format!("home-quick-{label}")))
                    .track_focus(&focus)
                    .tab_index(0)
                    .key_context("CollectionCard")
                    .role(gpui_kit::accesskit::Role::Button)
                    .aria_label(label)
                    .focus(|d| d.bg(palette.card_high))
                    .on_action(
                        cx.listener(move |this, _: &ActivateCollection, window, cx| {
                            this.navigate(keyboard_page.clone(), window, cx)
                        }),
                    )
                    .flex_1()
                    .min_w_0()
                    .p_4()
                    .rounded_2xl()
                    .bg(palette.card)
                    .border_1()
                    .border_color(palette.hairline)
                    .flex()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .hover(|d| d.bg(palette.card_high))
                    .child(
                        div()
                            .size(px(42.))
                            .rounded_full()
                            .bg(badge_bg)
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(icon).size_5().text_color(badge_fg)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(subtitle),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigate(page.clone(), window, cx)
                    }))
                    .into_any_element(),
            );
        }
        let shortcuts = if self.right_drawer.is_some() {
            let mut iter = quick_cards.into_iter();
            let row1 = div().flex().gap_3().children(iter.by_ref().take(2));
            let row2 = div().flex().gap_3().children(iter);
            div()
                .px_2()
                .flex()
                .flex_col()
                .gap_3()
                .child(row1)
                .child(row2)
        } else {
            div().px_2().flex().gap_3().children(quick_cards)
        };
        body = body.child(shortcuts);
        for (section_index, section) in self.snapshot.overview.home.iter().enumerate() {
            let page = section.page.clone();
            let scroll = self.home_scroll.entry(section.title).or_default().clone();
            // The shortcuts come first among the page's children.
            if let Some(height) = self.far_away(section_index + 1) {
                body = body.child(div().flex_shrink_0().h(height));
                continue;
            }
            let fits = section.rows.len() <= grid.columns;
            // One card stays in view to show where the shelf continues.
            let leap = grid.columns.saturating_sub(1).max(1) as f32;
            let mut shelf = div().flex_shrink_0().flex().flex_col().gap_3().child(
                div()
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child(section.title),
                    )
                    .when(!fits, |d| {
                        d.children(
                            [
                                (-1., IconName::ChevronLeft, "Previous collections"),
                                (1., IconName::ChevronRight, "More collections"),
                            ]
                            .into_iter()
                            .map(|(direction, icon, label)| {
                                let handle = scroll.clone();
                                Button::new((
                                    if direction < 0. {
                                        "shelf-prev"
                                    } else {
                                        "shelf-next"
                                    },
                                    section_index,
                                ))
                                .ghost()
                                .small()
                                .rounded_full()
                                .icon(Icon::new(icon))
                                .tooltip(label)
                                .accessibility_label(label)
                                .disabled(
                                    (direction < 0. && scroll.offset().x >= px(-0.5))
                                        || (direction > 0.
                                            && scroll.max_offset().x > px(0.)
                                            && -scroll.offset().x
                                                >= scroll.max_offset().x - px(0.5)),
                                )
                                .on_click(cx.listener(
                                    move |_, _, _, cx| {
                                        let mut offset = handle.offset();
                                        offset.x = (offset.x
                                            - px(direction * (card_width + grid.gap) * leap))
                                        .clamp(-handle.max_offset().x, px(0.));
                                        handle.set_offset(offset);
                                        cx.notify();
                                    },
                                ))
                            }),
                        )
                    })
                    .child(
                        Button::new(("shelf-all", section_index))
                            .ghost()
                            .small()
                            .rounded_full()
                            .label("See all")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.navigate(page.clone(), window, cx)
                            })),
                    ),
            );
            let mut strip = div()
                .id(("home-strip", section_index))
                .w_full()
                .flex()
                .items_start()
                .gap(px(grid.gap))
                .pb_3()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&scroll);
            let near = near(&scroll, card_width + grid.gap, grid.columns);
            for (index, row) in section.rows.iter().enumerate() {
                if !near.contains(&index) {
                    strip = strip.child(div().w(px(card_width)).flex_shrink_0());
                    continue;
                }
                strip = strip.child(div().w(px(card_width)).flex_shrink_0().child(
                    self.render_collection_card(
                        row.clone(),
                        format!("home-shelf-{}-{index}", section.title),
                        scrolling::FocusTarget::Shelf {
                            scroll: scroll.clone(),
                            item: index,
                            section: section_index,
                        },
                        card_width,
                        window,
                        cx,
                    ),
                ));
            }
            shelf = shelf.child(strip.horizontal_scrollbar(&scroll));
            body = body.child(shelf);
        }
        body.child(
            div()
                .px_2()
                .pt_4()
                .border_t_1()
                .border_color(palette.hairline)
                .font_family(cx.theme().mono_font_family.clone())
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Mixdio Studio · 100% Local & Offline · Pure-Rust Audio Pipeline"),
        )
        .track_scroll(&self.page_scroll)
        .vertical_scrollbar(&self.page_scroll)
        .into_any_element()
    }

    pub(in crate::ui) fn render_search_start(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.studio_palette();
        let mut body = div()
            .id("search-start")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .px_8()
            .pb(px(columns::DOCK_SPACE + 16.))
            .child({
                let mut inner = div()
                    .w_full()
                    .max_w(px(860.))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .p_5()
                            .rounded_2xl()
                            .bg(palette.card)
                            .border_1()
                            .border_color(palette.hairline)
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(cx.theme().primary)
                                    .child("SEARCH QUERY FILTERS"),
                            )
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("hires:true · lossless:true · dsd:true · cue:true · format:flac · rate>=96000 · bits>=24 · rg:missing · year>=2020"),
                            ),
                    )
                    .child(
                        div()
                            .pt_1()
                            .text_lg()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Explore your library"),
                    );
                for (label, description, page, icon) in [
                    (
                        "Albums",
                        "From the first track to the last",
                        Page::Albums,
                        IconName::Disc3,
                    ),
                    (
                        "Artists",
                        "The people behind your music",
                        Page::Artists,
                        IconName::Users,
                    ),
                    (
                        "Genres",
                        "Find the sound you are in the mood for",
                        Page::Genres,
                        IconName::Music,
                    ),
                    (
                        "Playlists",
                        "Your collection, your way",
                        Page::Playlists,
                        IconName::ListMusic,
                    ),
                ] {
                    let focus = self.collection_focus(
                        &format!("search-start-{label}"),
                        scrolling::FocusTarget::Body(match label {
                            "Albums" => 1,
                            "Artists" => 2,
                            "Genres" => 3,
                            _ => 4,
                        }),
                        window,
                        cx,
                    );
                    let keyboard_page = page.clone();
                    inner = inner.child(
                        div()
                            .id(SharedString::from(format!("search-start-{label}")))
                            .track_focus(&focus)
                            .tab_index(0)
                            .key_context("CollectionCard")
                            .role(gpui_kit::accesskit::Role::Button)
                            .aria_label(label)
                            .focus(|d| d.bg(palette.card_high))
                            .on_action(
                                cx.listener(move |this, _: &ActivateCollection, window, cx| {
                                    this.navigate(keyboard_page.clone(), window, cx)
                                }),
                            )
                            .p_4()
                            .rounded_2xl()
                            .bg(palette.card)
                            .border_1()
                            .border_color(palette.hairline)
                            .flex()
                            .items_center()
                            .gap_4()
                            .cursor_pointer()
                            .hover(|d| d.bg(palette.card_high))
                            .child(
                                div()
                                    .size(px(40.))
                                    .rounded_full()
                                    .bg(cx.theme().primary.opacity(0.14))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Icon::new(icon).size_5().text_color(cx.theme().primary)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::BOLD)
                                            .child(label),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(description),
                                    ),
                            )
                            .child(
                                Icon::new(IconName::ChevronRight)
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.navigate(page.clone(), window, cx)
                            })),
                    );
                }
                inner
            });
        body = body
            .track_scroll(&self.page_scroll)
            .vertical_scrollbar(&self.page_scroll);
        body.into_any_element()
    }
}
