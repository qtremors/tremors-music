// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Refined Dark Studio / OLED / Crisp Light surface & accent theme system.

use super::*;

#[derive(Clone, Copy)]
pub(in crate::ui) struct StudioPalette {
    pub card: Hsla,
    pub dock: Hsla,
    pub pill: Hsla,
    pub gold: Hsla,
    pub gold_bg: Hsla,
    pub emerald: Hsla,
    pub emerald_bg: Hsla,
}

impl MusicApp {
    pub(in crate::ui) fn studio_palette(&self) -> StudioPalette {
        if self.preferences.light_theme {
            StudioPalette {
                card: rgb(0xffffff).into(),
                dock: rgb(0xf6f7fa).into(),
                pill: rgb(0xe8ebf2).into(),
                gold: rgb(0xa16207).into(),
                gold_bg: rgba(0xd977061e).into(),
                emerald: rgb(0x15803d).into(),
                emerald_bg: rgba(0x16a34a1c).into(),
            }
        } else if self.preferences.oled_theme {
            StudioPalette {
                card: rgb(0x0c0e13).into(),
                dock: rgb(0x08090d).into(),
                pill: rgb(0x161922).into(),
                gold: rgb(0xeab308).into(),
                gold_bg: rgba(0xeab30824).into(),
                emerald: rgb(0x4ade80).into(),
                emerald_bg: rgba(0x22c55e22).into(),
            }
        } else {
            StudioPalette {
                card: rgb(0x161921).into(),
                dock: rgb(0x12151c).into(),
                pill: rgb(0x1f2430).into(),
                gold: rgb(0xf0c154).into(),
                gold_bg: rgba(0xeab30822).into(),
                emerald: rgb(0x4ade80).into(),
                emerald_bg: rgba(0x22c55e22).into(),
            }
        }
    }

    pub(in crate::ui) fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                "Red" => 0xc81e24,
                "Blue" => 0x1d4ed8,
                "Purple" => 0x7e22ce,
                "Orange" => 0xc2410c,
                "Teal" => 0x0f766e,
                "Green" => 0x15803d,
                _ => 0x181b22,
            }
        } else {
            match accent {
                "Red" => 0xe5484d,
                "Blue" => 0x3b82f6,
                "Purple" => 0xa855f7,
                "Orange" => 0xf59e0b,
                "Teal" => 0x14b8a6,
                "Green" => 0x22c55e,
                _ => 0xf2f4f8,
            }
        };
        let foreground = if !light && !matches!(accent, "Red" | "Blue" | "Purple") {
            rgb(0x111318).into()
        } else {
            rgb(0xffffff).into()
        };
        Theme::update(cx, |theme| {
            let (background, sidebar, card, muted, border, text, secondary, input) = if light {
                (
                    0xf8f9fb, 0xeff1f6, 0xffffff, 0xe6eaf2, 0xdbe0ea, 0x14171f, 0x5c6475, 0xffffff,
                )
            } else if self.preferences.oled_theme {
                (
                    0x000000, 0x07080b, 0x0c0e13, 0x161922, 0x1e222d, 0xf3f5f8, 0x8e96a8, 0x0b0d12,
                )
            } else {
                (
                    0x0e1015, 0x13161d, 0x161921, 0x202531, 0x252a36, 0xf2f4f8, 0x8b93a5, 0x13161e,
                )
            };
            theme.colors.background = rgb(background).into();
            theme.colors.sidebar = rgb(sidebar).into();
            theme.colors.sidebar_border = rgb(border).into();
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
            hover.l = (hover.l + 0.05).min(1.);
            let mut active = primary;
            active.l = (active.l - 0.05).max(0.);
            theme.colors.primary = primary;
            theme.colors.primary_foreground = foreground;
            theme.colors.primary_hover = hover;
            theme.colors.primary_active = active;
            theme.colors.button_primary = rgb(color).into();
            theme.colors.button_primary_foreground = foreground;
            theme.colors.button_primary_hover = hover;
            theme.colors.button_primary_active = active;
            theme.colors.ring = rgb(color).into();
            theme.colors.slider_bar = rgb(color).into();
        });
        cx.notify();
    }
}
