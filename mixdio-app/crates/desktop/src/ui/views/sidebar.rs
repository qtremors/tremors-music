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
                "/../../../assets/Mixdio-128.png"
            ))
            .to_vec(),
        ))
    })
    .clone()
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
                    | (Page::CheckUp | Page::Issue(_), Page::Folders)
            );
        // Pages with tracks of their own can be played from here.
        let playable = matches!(
            page,
            Page::Library
                | Page::Favorites
                | Page::Recent
                | Page::Playlist(_)
                | Page::SmartPlaylist(_)
        );
        let menu = playable.then(|| self.collection_menu(&page, false, cx));
        let keyboard_page = page.clone();
        let drop_page = page.clone();
        let accepts = matches!(page, Page::Playlist(_) | Page::Playlists | Page::Favorites);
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
        let link = div()
            .id(id)
            .tab_index(0)
            .key_context("CollectionCard")
            .role(gpui_kit::accesskit::Role::Link)
            .aria_label(label.to_owned())
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(|d| d.border_color(cx.theme().primary))
            .on_action(
                cx.listener(move |this, _: &ActivateCollection, window, cx| {
                    this.navigate(keyboard_page.clone(), window, cx)
                }),
            )
            .when(accepts, |d| {
                let mark = cx.theme().primary;
                d.drag_over::<Drag>(move |d, _, _, _| d.bg(mark.opacity(0.35)))
                    .on_drop(cx.listener(move |this, drag: &Drag, window, cx| {
                        match &drop_page {
                            Page::Playlist(id) => this.drop_on_playlist(drag, *id, None),
                            Page::Favorites => {
                                this.act(Act::Favorite(true), &drag.target, window, cx)
                            }
                            _ => this.act(Act::AddToPlaylist, &drag.target, window, cx),
                        }
                        cx.notify();
                    }))
            })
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
            );
        match menu {
            Some(menu) => link.context_menu(menu).into_any_element(),
            None => link.into_any_element(),
        }
    }

    /// Title of a group of links. Clicking it folds the group.
    fn section_heading(
        &self,
        title: &'static str,
        folded: bool,
        fold: fn(&mut Preferences) -> &mut bool,
        create: Button,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .mt_4()
            .mb_1()
            .pl_3()
            .pr_1()
            .flex()
            .items_center()
            .child(
                div()
                    .id(title)
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(cx.theme().muted_foreground.opacity(0.75))
                    .hover(|d| d.text_color(cx.theme().foreground))
                    .child(title.to_uppercase())
                    .child(
                        Icon::new(if folded {
                            IconName::ChevronRight
                        } else {
                            IconName::ChevronDown
                        })
                        .size_3(),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let folded = fold(&mut this.preferences);
                        *folded = !*folded;
                        this.save_preferences_soon();
                        cx.notify();
                    })),
            )
            .child(
                create
                    .ghost()
                    .small()
                    .rounded_full()
                    .icon(Icon::new(IconName::Plus).size_3()),
            )
    }

    pub(in crate::ui) fn render_sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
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
            .child(self.sidebar_link("Home", Page::Home, IconName::House, cx))
            .child(
                div()
                    .px_3()
                    .mt_4()
                    .mb_1()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(cx.theme().muted_foreground.opacity(0.75))
                    .child("LIBRARY"),
            );

        for (label, page, icon) in [
            ("Recently added", Page::Recent, IconName::CalendarPlus),
            ("Albums", Page::Albums, IconName::DiscAlbum),
            ("Artists", Page::Artists, IconName::Users),
            ("Songs", Page::Library, IconName::Music),
            ("Genres", Page::Genres, IconName::Tags),
            ("Favorites", Page::Favorites, IconName::Heart),
            ("Folders", Page::FolderBrowser, IconName::FolderTree),
            ("Listening", Page::Listening, IconName::ChartColumn),
        ] {
            navigation = navigation.child(self.sidebar_link(label, page, icon, cx));
        }

        let create = Button::new("sidebar-new-playlist")
            .accessibility_label("New playlist")
            .tooltip("New playlist · Ctrl+N")
            .on_click(cx.listener(|this, _, window, cx| this.new_playlist(window, cx)));
        let folded = self.preferences.fold_playlists;
        navigation = navigation.child(self.section_heading(
            "Playlists",
            folded,
            |preferences| &mut preferences.fold_playlists,
            create,
            cx,
        ));
        if !folded {
            navigation = navigation.child(self.sidebar_link(
                "All playlists",
                Page::Playlists,
                IconName::LayoutGrid,
                cx,
            ));
            for playlist in &self.snapshot.playlists {
                navigation = navigation.child(self.sidebar_link(
                    &playlist.name,
                    Page::Playlist(playlist.id),
                    IconName::ListMusic,
                    cx,
                ));
            }
        }

        let create = Button::new("sidebar-new-smart")
            .accessibility_label("New smart mix")
            .tooltip("New smart mix")
            .on_click(cx.listener(|this, _, window, cx| {
                this.edit_smart_mix(None, String::new(), window, cx);
            }));
        let folded = self.preferences.fold_mixes;
        navigation = navigation.child(self.section_heading(
            "Smart mixes",
            folded,
            |preferences| &mut preferences.fold_mixes,
            create,
            cx,
        ));
        let mixes = if folded {
            Vec::new()
        } else {
            mixdio_core::smart::all_smart_playlists(&self.preferences.smart_playlists)
        };
        for sp in mixes {
            let icon = match sp.id.as_str() {
                "builtin:daily" => IconName::Sparkles,
                "builtin:forgotten" => IconName::Clock,
                "builtin:hires" => IconName::AudioLines,
                "builtin:lossless" => IconName::Disc3,
                "builtin:missing-rg" => IconName::Gauge,
                _ => IconName::ListFilter,
            };
            navigation =
                navigation.child(self.sidebar_link(&sp.name, Page::SmartPlaylist(sp.id), icon, cx));
        }

        let total_songs = self.snapshot.songs.len();
        let lossless_count = self.snapshot.overview.lossless;
        let footer_text = if !self.initialized {
            "Offline".into()
        } else if total_songs == 0 {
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
            .size_full()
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
