// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Overview of tags and files that deserve attention, linking to the affected tracks.

use super::*;
use mixdio_core::checkup::{Finding, Issue};

fn issue_icon(issue: Issue) -> IconName {
    match issue {
        Issue::Duplicates => IconName::Copy,
        Issue::SplitAlbums => IconName::DiscAlbum,
        Issue::Untagged => IconName::Tag,
        Issue::NoTrackNumber => IconName::Hash,
        Issue::NoArtwork => IconName::Image,
        Issue::NoGenre => IconName::AudioWaveform,
        Issue::NoYear => IconName::Calendar,
    }
}

impl MusicApp {
    pub(in crate::ui) fn render_checkup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let findings = self.checkup.clone().unwrap_or_default();
        let mut list = div().w_full().max_w(px(860.)).flex().flex_col().gap_3();
        if self.checkup.is_some() && findings.iter().all(|finding| finding.tracks == 0) {
            list = list.child(
                div()
                    .py_4()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Everything is tagged, numbered, and illustrated. Nothing to do."),
            );
        }
        for finding in findings {
            list = list.child(self.render_finding(&finding, window, cx));
        }
        div()
            .id("checkup-content")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_8()
            .pb(px(columns::DOCK_SPACE + 16.))
            .child(list)
            .track_scroll(&self.page_scroll)
            .vertical_scrollbar(&self.page_scroll)
            .into_any_element()
    }

    fn render_finding(
        &self,
        finding: &Finding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.studio_palette();
        let issue = finding.issue;
        let clean = finding.tracks == 0;
        let (icon, foreground, background) = if clean {
            (IconName::Check, palette.emerald, palette.emerald_bg)
        } else {
            (issue_icon(issue), palette.gold, palette.gold_bg)
        };
        let count = if clean {
            "None".to_owned()
        } else {
            count_label(finding.tracks, "track")
        };
        let label = format!("{}: {count}", issue.title());
        let row = div()
            .id(SharedString::from(format!("issue-{issue:?}")))
            .p_4()
            .rounded_2xl()
            .bg(palette.card)
            .border_1()
            .border_color(palette.hairline)
            .flex()
            .items_center()
            .gap_4()
            .child(
                div()
                    .size(px(42.))
                    .rounded_full()
                    .bg(background)
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(icon).size_5().text_color(foreground)),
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
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .child(issue.title()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(issue.advice()),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .when(clean, |d| d.text_color(cx.theme().muted_foreground))
                    .when(!clean, |d| d.font_weight(FontWeight::BOLD))
                    .child(count),
            );
        if clean {
            return row.into_any_element();
        }
        let focus = self.collection_focus(
            &format!("issue-{issue:?}"),
            scrolling::FocusTarget::Body(0),
            window,
            cx,
        );
        row.track_focus(&focus)
            .tab_index(0)
            .key_context("CollectionCard")
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(label)
            .cursor_pointer()
            .hover(|d| d.bg(palette.card_high))
            .focus_visible(|d| d.border_color(cx.theme().primary))
            .child(Icon::new(IconName::ChevronRight).text_color(cx.theme().muted_foreground))
            .on_action(
                cx.listener(move |this, _: &ActivateCollection, window, cx| {
                    this.navigate(Page::Issue(issue), window, cx)
                }),
            )
            .on_click(
                cx.listener(move |this, _, window, cx| {
                    this.navigate(Page::Issue(issue), window, cx)
                }),
            )
            .into_any_element()
    }
}
