// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Fullscreen: artwork and controls in one half, lyrics in the other. Without lyrics, the artwork
//! takes the middle.

use super::*;

/// Room below the artwork for the title, seek bar, controls, and volume, and around the whole.
const CONTROLS_HEIGHT: f32 = 300.;

impl MusicApp {
    pub(in crate::ui) fn render_fullscreen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let light = self.preferences.light_theme;
        let tint = self.active_artwork_tint(cx);
        let has_lyrics = !self.lyric_lines.is_empty() || !self.lyric_plain_lines.is_empty();
        let viewport = window.viewport_size();
        let half = f32::from(viewport.width) * if has_lyrics { 0.5 } else { 1. };
        let cover_size = (f32::from(viewport.height) - CONTROLS_HEIGHT)
            .min(half - 128.)
            .clamp(200., 720.);

        let artwork = div()
            .w(px(half))
            .h_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(self.render_fullscreen_player(cover_size, cx));
        let halves = div()
            .size_full()
            .flex()
            .child(artwork)
            .when(has_lyrics, |d| {
                d.child(
                    div()
                        .w(px(half))
                        .h_full()
                        .min_w_0()
                        .pr_8()
                        .flex()
                        .child(self.render_lyric_lines(true, window, cx)),
                )
            });

        let background = cx.theme().background;
        let glow = tint.map_or(background, |tint| {
            background.blend(tint.opacity(if light { 0.30 } else { 0.42 }))
        });
        let root = div()
            .size_full()
            .relative()
            .bg(linear_gradient(
                145.,
                linear_color_stop(glow, 0.0),
                linear_color_stop(background, 0.9),
            ))
            .child(halves)
            .child(
                div()
                    .absolute()
                    .top_4()
                    .right_5()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(has_lyrics && self.lyric_tools, |d| {
                        d.child(self.render_lyric_tools(cx))
                    })
                    .when(has_lyrics, |d| d.child(self.lyric_tools_button(cx)))
                    .child(
                        Button::new("exit-fullscreen")
                            .ghost()
                            .small()
                            .rounded_full()
                            .icon(Icon::new(IconName::Minimize).size_4())
                            .accessibility_label("Exit fullscreen")
                            .tooltip("Exit fullscreen · Esc")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.fullscreen(window, cx)),
                            ),
                    ),
            );
        motion::enter(root, "fullscreen-enter", self.preferences.reduce_motion)
    }

    fn render_fullscreen_player(&mut self, cover_size: f32, cx: &mut Context<Self>) -> AnyElement {
        let light = self.preferences.light_theme;
        let current = self.queue.current().cloned();
        let cover = current.as_ref().and_then(|song| song.cover.clone());
        let title = current
            .as_ref()
            .map_or_else(|| "Nothing playing".into(), |song| song.title.clone());
        let artist = current.as_ref().map(|song| song.artist.clone());
        let album = current.as_ref().map(|song| song.album.clone());
        let pill = self.signal_pill(cx);
        let link = |id: &'static str, text: String, page: Page, cx: &mut Context<Self>| {
            div()
                .id(id)
                .truncate()
                .cursor_pointer()
                .hover(|d| d.text_color(cx.theme().foreground))
                .child(text)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.navigate(page.clone(), window, cx);
                }))
        };
        let mut credits = div()
            .flex()
            .min_w_0()
            .gap_2()
            .text_base()
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().muted_foreground);
        if let (Some(artist), Some(song)) = (artist, &current) {
            let page = mixdio_core::browsing::artist_page(song);
            credits = credits.child(link("fullscreen-artist", artist, page, cx));
            if let Some(album) = album.filter(|album| !album.is_empty()) {
                let page = Page::Album(album.clone(), song.album_artist.clone());
                credits = credits
                    .child("·")
                    .child(link("fullscreen-album", album, page, cx));
            }
        }
        div()
            .w(px(cover_size.max(360.)))
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .size(px(cover_size))
                    .rounded_2xl()
                    .shadow(theme::StudioPalette::artwork_shadow(light))
                    .child(motion::enter(
                        div().child(cover_element(cover, cover_size, cx)),
                        SharedString::from(format!(
                            "fullscreen-cover-{}",
                            current.as_ref().map_or(0, |song| song.id)
                        )),
                        self.preferences.reduce_motion,
                    )),
            )
            .child(
                div()
                    .w_full()
                    .mt_6()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_2xl()
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .child(title),
                            )
                            .child(credits),
                    )
                    .children(
                        current
                            .as_ref()
                            .map(|song| self.favorite_button("fullscreen-favorite", song, cx)),
                    ),
            )
            .child(div().w_full().mt_4().child(self.seek_controls(true, cx)))
            .child(div().mt_3().child(self.transport_controls(true, cx)))
            .child(
                div()
                    .w_full()
                    .mt_4()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().children(pill))
                    .child(self.volume_controls(120., cx)),
            )
            .into_any_element()
    }
}
