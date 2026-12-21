// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Refined Dark Studio sidebar with distinct iconography, active accent rail, Smart Mixes, and lossless library telemetry.

use super::*;

fn brand_mark() -> Arc<Image> {
    static MARK: std::sync::OnceLock<Arc<Image>> = std::sync::OnceLock::new();
    MARK.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../assets/TremorsMusic.png"
            ))
            .to_vec(),
        ))
    })
    .clone()
}

fn section_heading(title: &str, cx: &App) -> Div {
    div()
        .px_3()
        .mt_3()
        .mb_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().muted_foreground)
        .child(title.to_uppercase())
}

impl MusicApp {
    fn sidebar_link(
        &self,
        label: &str,
        page: Page,
        icon: IconName,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.page == page
            || matches!(
                (&self.page, &page),
                (Page::Album(..), Page::Albums)
                    | (Page::Artist(_), Page::Artists)
                    | (Page::Genre(_), Page::Genres)
            );
        let id = SharedString::from(match &page {
            Page::Playlist(id) => format!("nav-playlist-{id}"),
            Page::SmartPlaylist(id) => format!("nav-smart-{id}"),
            _ => format!("nav-{label}"),
        });
        div()
            .id(id)
            .relative()
            .w_full()
            .h(px(30.))
            .px_3()
            .rounded_md()
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_3()
            .when(selected, |d| d.bg(cx.theme().muted))
            .when(!selected, |d| d.hover(|h| h.bg(self.studio_palette().card)))
            .when(selected, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(7.))
                        .bottom(px(7.))
                        .w(px(3.))
                        .rounded_r_full()
                        .bg(cx.theme().primary),
                )
            })
            .child(Icon::new(icon).size_4().text_color(if selected {
                cx.theme().primary
            } else {
                cx.theme().muted_foreground
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .when(selected, |d| {
                        d.font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                    })
                    .when(!selected, |d| d.text_color(cx.theme().foreground))
                    .child(label.to_owned()),
            )
            .on_click(
                cx.listener(move |this, _, window, cx| this.navigate(page.clone(), window, cx)),
            )
            .into_any_element()
    }

    pub(in crate::ui) fn render_sidebar(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.studio_palette();
        let mut navigation = div()
            .id("library-navigation")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .pb_3()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(self.sidebar_link("Home", Page::Home, IconName::Activity, cx))
            .child(self.sidebar_link("Search", Page::Search, IconName::Search, cx))
            .child(section_heading("Library", cx));

        for (label, page, icon) in [
            ("Albums", Page::Albums, IconName::DiscAlbum),
            ("Artists", Page::Artists, IconName::Users),
            ("Songs", Page::Library, IconName::Music),
            ("Genres", Page::Genres, IconName::AudioWaveform),
            ("Favorites", Page::Favorites, IconName::Heart),
            ("Recently added", Page::Recent, IconName::ClockPlus),
            ("Recently played", Page::RecentlyPlayed, IconName::Clock),
            ("Most played", Page::MostPlayed, IconName::TrendingUp),
            ("Browse folders", Page::FolderBrowser, IconName::FolderTree),
        ] {
            navigation = navigation.child(self.sidebar_link(label, page, icon, cx));
        }

        // Smart Mixes (built-in audiophile queries + user custom mixes).
        navigation = navigation.child(
            div()
                .mt_3()
                .mb_1()
                .pl_3()
                .pr_1()
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().muted_foreground)
                        .child("SMART MIXES"),
                )
                .child(
                    Button::new("sidebar-new-smart")
                        .ghost()
                        .small()
                        .icon(Icon::new(IconName::Plus).size_3())
                        .accessibility_label("New smart mix")
                        .tooltip("New smart playlist")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.smart_name
                                .update(cx, |input, cx| input.set_value("", window, cx));
                            this.smart_query
                                .update(cx, |input, cx| input.set_value("", window, cx));
                            this.open_overlay(Overlay::CreateSmartPlaylist, window, cx);
                            cx.notify();
                        })),
                ),
        );
        for sp in tremors_core::smart::all_smart_playlists(&self.preferences.smart_playlists) {
            let icon = if sp.id == "builtin:hires" {
                IconName::AudioLines
            } else if sp.id == "builtin:lossless" {
                IconName::Disc3
            } else if sp.id == "builtin:missing-rg" {
                IconName::Gauge
            } else {
                IconName::Cpu
            };
            navigation =
                navigation.child(self.sidebar_link(&sp.name, Page::SmartPlaylist(sp.id), icon, cx));
        }

        // Curated Playlists.
        navigation = navigation
            .child(
                div()
                    .mt_5()
                    .mb_1()
                    .pl_3()
                    .pr_1()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child("PLAYLISTS"),
                    )
                    .child(
                        Button::new("sidebar-new-playlist")
                            .ghost()
                            .small()
                            .icon(Icon::new(IconName::Plus).size_3())
                            .accessibility_label("New playlist")
                            .tooltip("New playlist")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.playlist_name.update(cx, |input, cx| {
                                    input.set_value("", window, cx);
                                });
                                this.open_overlay(Overlay::CreatePlaylist, window, cx);
                                cx.notify();
                            })),
                    ),
            )
            .child(self.sidebar_link("All playlists", Page::Playlists, IconName::ListMusic, cx));

        for playlist in &self.snapshot.playlists {
            navigation = navigation.child(self.sidebar_link(
                &playlist.name,
                Page::Playlist(playlist.id),
                IconName::ListMusic,
                cx,
            ));
        }

        let total_songs = self.snapshot.songs.len();
        let lossless_count = self
            .snapshot
            .songs
            .iter()
            .filter(|s| s.is_lossless())
            .count();
        let footer_text = if total_songs == 0 {
            "Offline · No tracks yet".into()
        } else if lossless_count > 0 {
            format!(
                "{} · {} lossless",
                count_label(total_songs, "track"),
                lossless_count
            )
        } else {
            format!("{} · Offline", count_label(total_songs, "track"))
        };

        div()
            .w(px(236.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .h(px(56.))
                    .px_5()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        img(brand_mark())
                            .size(px(24.))
                            .flex_shrink_0()
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .child("Tremors"),
                    )
                    .child(
                        div()
                            .px_2()
                            .py(px(1.))
                            .rounded_full()
                            .bg(palette.pill)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().muted_foreground)
                            .child("STUDIO"),
                    ),
            )
            .child(navigation.overflow_y_scrollbar())
            .child(
                div()
                    .p_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(self.sidebar_link(
                        "Music folders",
                        Page::Folders,
                        IconName::FolderCog,
                        cx,
                    ))
                    .child(self.sidebar_link("Settings", Page::Settings, IconName::Settings, cx))
                    .child(
                        div()
                            .px_3()
                            .pt_2()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(footer_text),
                    ),
            )
            .into_any_element()
    }
}
