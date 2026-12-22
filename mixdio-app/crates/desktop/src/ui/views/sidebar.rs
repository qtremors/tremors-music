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
                "/../../../assets/Mixdio.png"
            ))
            .to_vec(),
        ))
    })
    .clone()
}

fn section_heading(title: &str, cx: &App) -> Div {
    div()
        .px_3()
        .mt_4()
        .mb_1()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(cx.theme().muted_foreground.opacity(0.75))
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
                    | (Page::Folder(_), Page::FolderBrowser)
            );
        let id = SharedString::from(match &page {
            Page::Playlist(id) => format!("nav-playlist-{id}"),
            Page::SmartPlaylist(id) => format!("nav-smart-{id}"),
            _ => format!("nav-{label}"),
        });
        let palette = self.studio_palette();
        let active_bg = cx.theme().primary.opacity(if self.preferences.light_theme {
            0.13
        } else {
            0.18
        });
        div()
            .id(id)
            .w_full()
            .h(px(34.))
            .px_3()
            .rounded_full()
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_3()
            .when(selected, |d| d.bg(active_bg))
            .when(!selected, |d| d.hover(|h| h.bg(palette.card)))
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
                        d.font_weight(FontWeight::BOLD)
                            .text_color(cx.theme().primary)
                    })
                    .when(!selected, |d| {
                        d.font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground.opacity(0.9))
                    })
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
            .child(section_heading("Library", cx));

        for (label, page, icon) in [
            ("Albums", Page::Albums, IconName::DiscAlbum),
            ("Artists", Page::Artists, IconName::Users),
            ("Songs", Page::Library, IconName::Music),
            ("Genres", Page::Genres, IconName::AudioWaveform),
            ("Favorites", Page::Favorites, IconName::Heart),
            ("Folders", Page::FolderBrowser, IconName::FolderTree),
        ] {
            navigation = navigation.child(self.sidebar_link(label, page, icon, cx));
        }

        // Curated Playlists.
        navigation = navigation
            .child(
                div()
                    .mt_4()
                    .mb_1()
                    .pl_3()
                    .pr_1()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(cx.theme().muted_foreground.opacity(0.75))
                            .child("PLAYLISTS"),
                    )
                    .child(
                        Button::new("sidebar-new-playlist")
                            .ghost()
                            .small()
                            .rounded_full()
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

        // Smart Mixes (built-in audiophile queries + user custom mixes).
        navigation = navigation.child(
            div()
                .mt_4()
                .mb_1()
                .pl_3()
                .pr_1()
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(cx.theme().muted_foreground.opacity(0.75))
                        .child("SMART MIXES"),
                )
                .child(
                    Button::new("sidebar-new-smart")
                        .ghost()
                        .small()
                        .rounded_full()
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
        for sp in mixdio_core::smart::all_smart_playlists(&self.preferences.smart_playlists) {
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
            .w(px(columns::SIDEBAR_WIDTH))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(palette.hairline)
            .child(
                div()
                    .h(px(60.))
                    .px_5()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        img(brand_mark())
                            .size(px(26.))
                            .flex_shrink_0()
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Mixdio"),
                    )
                    .child(
                        div()
                            .px_2()
                            .py(px(2.))
                            .rounded_full()
                            .bg(palette.pill)
                            .font_family(cx.theme().mono_font_family.clone())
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
                    .border_color(palette.hairline)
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
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(footer_text),
                    ),
            )
            .into_any_element()
    }
}
