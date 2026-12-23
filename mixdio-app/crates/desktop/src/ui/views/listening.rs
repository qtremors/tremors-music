// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Listening history: totals, activity over time, and favorite music for a period.

use super::*;
use gpui_kit::component::tooltip::Tooltip;
use mixdio_core::listening::{Period, Ranked, Report, time_label};

const CHART_HEIGHT: f32 = 132.;

/// One bar of a chart: axis label, tooltip, and value.
struct Bar {
    label: Option<String>,
    tooltip: String,
    value: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Ranking {
    Tracks,
    Artists,
    Albums,
}

fn change_label(report: &Report) -> String {
    let Some(previous) = report.previous_seconds else {
        return report
            .since
            .as_ref()
            .map_or_else(String::new, |since| format!("Since {since}"));
    };
    let change = (report.seconds / previous - 1.) * 100.;
    let span = report.period.label();
    if change.abs() < 1. {
        format!("Same as the previous {span}")
    } else if change > 999. {
        format!("Far more than the previous {span}")
    } else {
        format!(
            "{:.0}% {} than the previous {span}",
            change.abs(),
            if change > 0. { "more" } else { "less" }
        )
    }
}

impl MusicApp {
    pub(in crate::ui) fn render_listening(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_5()
            .child(self.render_period_tabs(cx));
        if let Some(report) = self.listening_report.clone() {
            content = if report.is_empty() {
                let (title, detail) = if !self.preferences.remember_listening {
                    (
                        "Listening history is off",
                        "Turn it on in Settings, under Playback, to see what you listen to.",
                    )
                } else if report.since.is_some() {
                    (
                        "A quiet stretch",
                        "Nothing was played in this period. Try a longer one.",
                    )
                } else {
                    (
                        "Your history starts now",
                        "Play some music and your listening will appear here. It never leaves this computer.",
                    )
                };
                content.child(self.render_empty(title, detail, IconName::Headphones, false, cx))
            } else {
                content
                    .child(self.render_listening_totals(&report, cx))
                    .child(self.render_activity(&report, cx))
                    .child(self.render_rankings(&report, window, cx))
            };
        }
        div()
            .id("listening-content")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_8()
            .pb(px(columns::DOCK_SPACE + 16.))
            .child(content)
            .track_scroll(&self.page_scroll)
            .vertical_scrollbar(&self.page_scroll)
            .into_any_element()
    }

    fn render_period_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let mut tabs = div()
            .p(px(3.))
            .rounded_full()
            .bg(palette.pill)
            .flex()
            .items_center()
            .gap_1();
        for period in Period::ALL {
            let selected = self.listening_period == period;
            tabs = tabs.child(
                Button::new(period.label())
                    .small()
                    .rounded_full()
                    .label(period.label())
                    .selected(selected)
                    .when(selected, |b| b.primary())
                    .when(!selected, |b| b.ghost())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.listening_period = period;
                        this.refresh_report();
                        cx.notify();
                    })),
            );
        }
        div().flex().child(tabs).into_any_element()
    }

    /// Time listened leads in the colour of the most played music, beside three smaller figures.
    fn render_listening_totals(&mut self, report: &Report, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let light = self.preferences.light_theme;
        let cover = report
            .top_albums
            .iter()
            .chain(&report.top_tracks)
            .find_map(|item| item.cover.clone());
        let tint = self
            .artwork_tint(cover.as_ref(), cx)
            .unwrap_or(cx.theme().primary);
        let hero = div()
            .flex_grow(2.)
            .flex_shrink(1.)
            .flex_basis(px(320.))
            .p_5()
            .rounded_2xl()
            .bg(linear_gradient(
                120.,
                linear_color_stop(tint.opacity(if light { 0.16 } else { 0.26 }), 0.),
                linear_color_stop(palette.card, 1.),
            ))
            .border_1()
            .border_color(palette.hairline)
            .flex()
            .flex_col()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .child("Listening time"),
            )
            .child(
                div()
                    .text_size(px(34.))
                    .line_height(px(40.))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .child(time_label(report.seconds)),
            )
            .child(
                div().flex().child(
                    div()
                        .px_3()
                        .py_1()
                        .rounded_full()
                        .bg(cx.theme().foreground.opacity(0.09))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(change_label(report)),
                ),
            );

        let mut figures = div()
            .flex_grow(3.)
            .flex_shrink(1.)
            .flex_basis(px(400.))
            .flex()
            .gap_3();
        for (icon, value, label, detail) in [
            (
                IconName::Play,
                report.plays.to_string(),
                if report.plays == 1 { "play" } else { "plays" },
                format!("{} skipped early", report.skips),
            ),
            (
                IconName::Music,
                report.tracks.to_string(),
                if report.tracks == 1 {
                    "track"
                } else {
                    "different tracks"
                },
                format!("by {}", count_label(report.artists, "artist")),
            ),
            (
                IconName::Flame,
                report.streak.to_string(),
                if report.streak == 1 {
                    "day in a row"
                } else {
                    "days in a row"
                },
                format!("Longest: {}", count_label(report.longest_streak, "day")),
            ),
        ] {
            figures = figures.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .p_5()
                    .rounded_2xl()
                    .bg(palette.card)
                    .border_1()
                    .border_color(palette.hairline)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .size(px(30.))
                            .mb_2()
                            .rounded_full()
                            .bg(cx.theme().primary.opacity(0.14))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(icon).size_4().text_color(cx.theme().primary)),
                    )
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child(value),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(detail),
                    ),
            );
        }
        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .child(hero)
            .child(figures)
            .into_any_element()
    }

    fn render_activity(&self, report: &Report, cx: &mut Context<Self>) -> AnyElement {
        // Label a handful of bars so dates never collide.
        let every = report.buckets.len().div_ceil(8).max(1);
        let last = report.buckets.len().saturating_sub(1);
        let days = report
            .buckets
            .iter()
            .enumerate()
            .map(|(index, bucket)| Bar {
                label: (last - index)
                    .is_multiple_of(every)
                    .then(|| bucket.label.clone()),
                tooltip: format!(
                    "{} · {} · {}",
                    bucket.name,
                    time_label(bucket.seconds),
                    count_label(bucket.plays, "play")
                ),
                value: bucket.seconds,
            })
            .collect();
        let hours = report
            .hours
            .iter()
            .enumerate()
            .map(|(hour, seconds)| Bar {
                label: hour.is_multiple_of(6).then(|| format!("{hour:02}")),
                tooltip: format!(
                    "{hour:02}:00 to {:02}:00 · {}",
                    (hour + 1) % 24,
                    time_label(*seconds)
                ),
                value: *seconds,
            })
            .collect();
        let favorite = report
            .favorite_hour()
            .map(|hour| format!("Mostly around {hour:02}:00"))
            .unwrap_or_default();
        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .child(
                self.render_chart("activity", "Listening time", String::new(), days, cx)
                    .flex_grow(2.)
                    .min_w(px(360.)),
            )
            .child(
                self.render_chart("hours", "Time of day", favorite, hours, cx)
                    .min_w(px(260.)),
            )
            .into_any_element()
    }

    fn render_chart(
        &self,
        id: &'static str,
        title: &'static str,
        detail: String,
        bars: Vec<Bar>,
        cx: &mut Context<Self>,
    ) -> Div {
        let palette = self.studio_palette();
        let peak = bars.iter().map(|bar| bar.value).fold(0., f64::max);
        let accent = cx.theme().primary;
        let mut plot = div()
            .h(px(CHART_HEIGHT))
            .flex()
            .items_end()
            .border_b_1()
            .border_color(palette.hairline);
        let mut axis = div().h(px(16.)).flex();
        for (index, bar) in bars.into_iter().enumerate() {
            let height = if peak > 0. && bar.value > 0. {
                ((bar.value / peak) as f32 * CHART_HEIGHT).max(3.)
            } else {
                0.
            };
            let tooltip = SharedString::from(bar.tooltip);
            // The whole column responds, so short bars are easy to inspect.
            plot = plot.child(
                div()
                    .id((id, index))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(px(1.))
                    .flex()
                    .items_end()
                    .justify_center()
                    .rounded_t(px(4.))
                    .hover(|d| d.bg(palette.card_high))
                    .aria_label(tooltip.clone())
                    .child(
                        div()
                            .w_full()
                            .max_w(px(26.))
                            .h(px(height))
                            .rounded_t(px(4.))
                            .bg(accent),
                    )
                    .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx)),
            );
            axis = axis.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_center()
                    .children(bar.label.map(|label| div().flex_shrink_0().child(label))),
            );
        }
        div()
            .flex_1()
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
                    .mb_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(div().text_base().font_weight(FontWeight::BOLD).child(title))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(if detail.is_empty() {
                                format!("Most: {}", time_label(peak))
                            } else {
                                detail
                            }),
                    ),
            )
            .child(plot)
            .child(
                axis.font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            )
    }

    fn render_rankings(
        &self,
        report: &Report,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.studio_palette();
        let mut lists = div().flex().flex_wrap().items_start().gap_3();
        for (kind, title, ranked) in [
            (Ranking::Tracks, "Top tracks", &report.top_tracks),
            (Ranking::Artists, "Top artists", &report.top_artists),
            (Ranking::Albums, "Top albums", &report.top_albums),
        ] {
            if ranked.is_empty() {
                continue;
            }
            let mut card = div()
                .flex_1()
                .min_w(px(270.))
                .p_3()
                .rounded_2xl()
                .bg(palette.card)
                .border_1()
                .border_color(palette.hairline)
                .flex()
                .flex_col()
                .child(
                    div()
                        .px_2()
                        .h(px(36.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_base().font_weight(FontWeight::BOLD).child(title))
                        .when(kind == Ranking::Tracks, |d| {
                            d.child(
                                Button::new("play-top-tracks")
                                    .ghost()
                                    .small()
                                    .rounded_full()
                                    .icon(crate::ui::assets::Solid::Play.icon().size_3())
                                    .label("Play all")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.play_top_tracks(0);
                                        cx.notify();
                                    })),
                            )
                        }),
                );
            for (index, item) in ranked.iter().enumerate() {
                card = card.child(self.render_ranked(kind, index, item, window, cx));
            }
            lists = lists.child(card);
        }
        lists.into_any_element()
    }

    fn render_ranked(
        &self,
        kind: Ranking,
        index: usize,
        item: &Ranked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.studio_palette();
        let id = match kind {
            Ranking::Tracks => "top-track",
            Ranking::Artists => "top-artist",
            Ranking::Albums => "top-album",
        };
        // The favorite of the period gets large artwork; the rest stay compact.
        let first = index == 0;
        let row = div()
            .id((id, index))
            .h(px(if first { 84. } else { 48. }))
            .px_2()
            .rounded_xl()
            .flex()
            .items_center()
            .gap_3()
            .when(!first, |row| {
                row.child(
                    div()
                        .w(px(18.))
                        .flex_shrink_0()
                        .text_right()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child((index + 1).to_string()),
                )
            })
            .child(
                div()
                    .size(px(if first { 68. } else { 36. }))
                    .flex_shrink_0()
                    .child(if first || kind == Ranking::Artists {
                        collection_artwork(
                            item.cover.clone(),
                            if first { 68. } else { 36. },
                            kind == Ranking::Artists,
                            cx,
                        )
                    } else {
                        cover_element(item.cover.clone(), 36., cx)
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .when(first, |d| {
                                d.line_clamp(2).text_base().font_weight(FontWeight::BOLD)
                            })
                            .when(!first, |d| {
                                d.truncate().text_sm().font_weight(FontWeight::MEDIUM)
                            })
                            .child(item.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(item.subtitle.clone()),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(count_label(item.plays, "play")),
            );
        // Music that left the library stays in the history but has nowhere to lead.
        if item.song_id.is_none() {
            return row.opacity(0.6).into_any_element();
        }
        let focus = self.collection_focus(
            &format!("{id}-{index}"),
            scrolling::FocusTarget::Body(0),
            window,
            cx,
        );
        let target = match kind {
            Ranking::Tracks => None,
            Ranking::Artists => Some(Page::Artist(item.title.clone())),
            Ranking::Albums => Some(Page::Album(item.title.clone(), item.subtitle.clone())),
        };
        let keyboard_target = target.clone();
        let open = move |this: &mut Self,
                         target: &Option<Page>,
                         window: &mut Window,
                         cx: &mut Context<Self>| {
            match target {
                Some(page) => this.navigate(page.clone(), window, cx),
                None => this.play_top_tracks(index),
            }
            cx.notify();
        };
        row.track_focus(&focus)
            .tab_index(0)
            .key_context("CollectionCard")
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(match kind {
                Ranking::Tracks => format!("Play {}", item.title),
                _ => format!("Open {}", item.title),
            })
            .cursor_pointer()
            .hover(|d| d.bg(palette.card_high))
            .focus_visible(|d| d.bg(palette.card_high))
            .on_action(
                cx.listener(move |this, _: &ActivateCollection, window, cx| {
                    open(this, &keyboard_target, window, cx)
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| open(this, &target, window, cx)))
            .into_any_element()
    }

    /// Queue the most played tracks of the period, starting at a rank.
    fn play_top_tracks(&mut self, rank: usize) {
        let Some(report) = &self.listening_report else {
            return;
        };
        let find = |id: i64| self.snapshot.songs.iter().find(|song| song.id == id);
        let mut selected = 0;
        let mut songs = Vec::new();
        for (index, item) in report.top_tracks.iter().enumerate() {
            if index == rank {
                selected = songs.len();
            }
            songs.extend(item.song_id.and_then(find).cloned());
        }
        if songs.is_empty() {
            return;
        }
        self.queue.replace(songs, selected);
        self.load_current();
        self.queue_changed();
    }
}
