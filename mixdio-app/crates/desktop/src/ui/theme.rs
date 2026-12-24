// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Mixdio tonal surface, typography, shadow, and dynamic artwork color system.

use super::*;

#[derive(Clone, Copy)]
pub(in crate::ui) struct StudioPalette {
    pub card: Hsla,
    pub card_high: Hsla,
    pub dock: Hsla,
    pub pill: Hsla,
    pub hairline: Hsla,
    /// Edge of surfaces that float over other content.
    pub outline: Hsla,
    pub gold: Hsla,
    pub gold_bg: Hsla,
    pub emerald: Hsla,
    pub emerald_bg: Hsla,
}

impl StudioPalette {
    /// Lifts dialogs off the dimmed window behind them.
    pub fn dialog_shadow(light: bool) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: hsla(0., 0., 0., if light { 0.14 } else { 0.5 }),
            offset: point(px(0.), px(12.)),
            blur_radius: px(32.),
            spread_radius: px(-4.),
            inset: false,
        }]
    }

    pub fn artwork_shadow(light: bool) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: if light {
                hsla(0., 0., 0., 0.16)
            } else {
                hsla(0., 0., 0., 0.45)
            },
            offset: point(px(0.), px(4.)),
            blur_radius: px(12.),
            spread_radius: px(-2.),
            inset: false,
        }]
    }
}

impl MusicApp {
    pub(in crate::ui) fn studio_palette(&self) -> StudioPalette {
        if self.preferences.light_theme {
            StudioPalette {
                card: rgb(0xffffff).into(),
                card_high: rgb(0xf0f0f5).into(),
                dock: rgb(0xffffff).into(),
                pill: rgb(0xebebef).into(),
                hairline: rgba(0x00000014).into(),
                outline: rgba(0x00000024).into(),
                gold: rgb(0x9a5c04).into(),
                gold_bg: rgba(0xd977061e).into(),
                emerald: rgb(0x15803d).into(),
                emerald_bg: rgba(0x16a34a1c).into(),
            }
        } else if self.preferences.oled_theme {
            StudioPalette {
                card: rgb(0x0f0f13).into(),
                card_high: rgb(0x191920).into(),
                dock: rgb(0x0d0d11).into(),
                pill: rgb(0x1a1a22).into(),
                hairline: rgba(0xffffff12).into(),
                outline: rgba(0xffffff26).into(),
                gold: rgb(0xf2c14e).into(),
                gold_bg: rgba(0xf2c14e24).into(),
                emerald: rgb(0x4ade80).into(),
                emerald_bg: rgba(0x22c55e22).into(),
            }
        } else {
            StudioPalette {
                // Warm-neutral obsidian charcoal surfaces so colorful album artwork pops.
                card: rgb(0x1a1a1f).into(),
                card_high: rgb(0x24242b).into(),
                dock: rgb(0x17171c).into(),
                pill: rgb(0x25252d).into(),
                hairline: rgba(0xffffff10).into(),
                outline: rgba(0xffffff1f).into(),
                gold: rgb(0xf2c14e).into(),
                gold_bg: rgba(0xf2c14e22).into(),
                emerald: rgb(0x4ade80).into(),
                emerald_bg: rgba(0x22c55e22).into(),
            }
        }
    }

    /// Accent colour for a cover. Covers are analysed in the background, so the first call for a
    /// cover returns `None` and the view refreshes when the colour is known.
    pub(in crate::ui) fn artwork_tint(
        &mut self,
        cover: Option<&PathBuf>,
        cx: &mut Context<Self>,
    ) -> Option<Hsla> {
        let path = cover?;
        let Some(cached) = self.cover_palette_cache.get(path) else {
            if self.cover_palette_cache.len() > 512 {
                self.cover_palette_cache.clear();
            }
            self.cover_palette_cache.insert(path.clone(), None);
            let path = path.clone();
            let source = path.clone();
            let extracted = cx
                .background_executor()
                .spawn(async move { mixdio_core::scanner::extract_cover_hsl(&source) });
            cx.spawn(async move |this, cx| {
                let color = extracted.await;
                let _ = this.update(cx, |this, cx| {
                    this.cover_palette_cache.insert(path, color);
                    cx.notify();
                });
            })
            .detach();
            return None;
        };
        cached.map(|(h, s, l)| {
            if self.preferences.light_theme {
                hsla(h, s.clamp(0.30, 0.65), l.clamp(0.45, 0.62), 1.0)
            } else {
                hsla(h, s.clamp(0.38, 0.78), l.clamp(0.40, 0.56), 1.0)
            }
        })
    }

    pub(in crate::ui) fn active_artwork_tint(&mut self, cx: &mut Context<Self>) -> Option<Hsla> {
        let cover = self.queue.current().and_then(|s| s.cover.clone());
        self.artwork_tint(cover.as_ref(), cx)
    }

    pub(in crate::ui) fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.preferences.follow_system {
            self.preferences.light_theme = matches!(
                window.appearance(),
                WindowAppearance::Light | WindowAppearance::VibrantLight
            );
        }
        Theme::change(
            if self.preferences.light_theme {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            },
            Some(window),
            cx,
        );
        let light = self.preferences.light_theme;
        let accent = self.preferences.accent.as_str();
        let color = if light {
            match accent {
                "Red" => 0xd92638,
                "Blue" => 0x2563eb,
                "Purple" => 0x7c3aed,
                "Orange" => 0xd97706,
                "Teal" => 0x0d9488,
                "Green" => 0x16a34a,
                _ => 0x18181d,
            }
        } else {
            match accent {
                "Red" => 0xfa2d48, // Vibrant crimson-rose accent
                "Blue" => 0x4f8eff,
                "Purple" => 0xb36bff,
                "Orange" => 0xff9f2e,
                "Teal" => 0x2dd4bf,
                "Green" => 0x34d399,
                _ => 0xf4f4f6,
            }
        };
        let foreground = if !light && !matches!(accent, "Red" | "Blue" | "Purple") {
            rgb(0x111115).into()
        } else {
            rgb(0xffffff).into()
        };
        Theme::update(cx, |theme| {
            theme.font_family = "Manrope".into();
            theme.mono_font_family = "JetBrains Mono".into();
            theme.font_size = px(14.);
            theme.mono_font_size = px(12.);
            theme.radius = px(12.);
            theme.radius_lg = px(20.);

            let (background, sidebar, card, muted, border, text, secondary, input) = if light {
                (
                    0xf6f6f9, 0xeeeef3, 0xffffff, 0xe8e8ef, 0xe0e0e8, 0x121217, 0x626270, 0xcfcfda,
                )
            } else if self.preferences.oled_theme {
                (
                    0x000000, 0x07070a, 0x0f0f13, 0x1a1a22, 0x202028, 0xf5f5f7, 0x8e8e9b, 0x34343f,
                )
            } else {
                (
                    0x0f0f12, 0x141418, 0x1a1a1f, 0x24242c, 0x26262f, 0xf5f5f7, 0x90909e, 0x3b3b47,
                )
            };
            theme.colors.background = rgb(background).into();
            theme.colors.sidebar = rgb(sidebar).into();
            theme.colors.sidebar_border = if light {
                rgba(0x00000012).into()
            } else {
                rgba(0xffffff0d).into()
            };
            theme.colors.muted = rgb(muted).into();
            theme.colors.border = rgb(border).into();
            theme.colors.foreground = rgb(text).into();
            theme.colors.muted_foreground = rgb(secondary).into();
            theme.colors.popover = rgb(card).into();
            theme.colors.popover_foreground = rgb(text).into();
            theme.colors.secondary = rgb(card).into();
            theme.colors.secondary_hover = rgb(muted).into();
            theme.colors.secondary_active = rgb(border).into();
            theme.colors.secondary_foreground = rgb(text).into();
            theme.colors.input = rgb(input).into();
            theme.colors.list = rgb(background).into();
            theme.colors.list_even = rgb(sidebar).into();
            theme.colors.list_hover = rgb(muted).into();

            let primary: Hsla = rgb(color).into();
            let mut hover = primary;
            hover.l = (hover.l + 0.04).min(1.);
            let mut active = primary;
            active.l = (active.l - 0.04).max(0.);
            theme.colors.primary = primary;
            theme.colors.primary_foreground = foreground;
            theme.colors.primary_hover = hover;
            theme.colors.primary_active = active;
            theme.colors.button_primary = primary;
            theme.colors.button_primary_foreground = foreground;
            theme.colors.button_primary_hover = hover;
            theme.colors.button_primary_active = active;
            theme.colors.ring = primary;
            let white: Hsla = rgb(0xffffff).into();
            theme.colors.slider_bar = primary;
            theme.colors.slider_thumb = white;
            theme.tokens.slider_bar = primary.into();
            theme.tokens.slider_thumb = white.into();
            // The page color would leave a black knob on a dark switch.
            theme.colors.switch_thumb = white;
            theme.tokens.switch_thumb = white.into();
        });
        cx.notify();
    }
}
