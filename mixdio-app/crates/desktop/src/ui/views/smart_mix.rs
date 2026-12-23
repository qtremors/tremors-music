// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Create and edit smart mixes, with common rules one click away and a live preview.

use super::*;
use mixdio_core::smart::{Query, SmartPlaylist};

/// Tracks named in the preview.
const PREVIEW: usize = 3;

const RULES: [(&str, &str); 16] = [
    ("Favorites", "favorite:true"),
    ("Unplayed", "unplayed:true"),
    ("Added this month", "added<30d"),
    ("Not heard lately", "lastplayed>60d"),
    ("Under 4 min", "duration<4m"),
    ("Hi-Res", "hires:true"),
    ("Lossless", "lossless:true"),
    ("DSD", "dsd:true"),
    ("CUE", "cue:true"),
    ("FLAC", "format:flac"),
    ("96 kHz+", "rate>=96000"),
    ("No ReplayGain", "rg:missing"),
    ("Most played first", "sort:plays"),
    ("Newest first", "sort:added"),
    ("Shuffled daily", "sort:random"),
    ("Only 50", "limit:50"),
];

/// Add a rule, or take it out if it is already there. Only one order and one limit apply.
fn toggle_rule(query: &str, rule: &str) -> String {
    let exclusive = ["sort:", "limit:"]
        .into_iter()
        .find(|prefix| rule.starts_with(prefix));
    let present = query.split_whitespace().any(|term| term == rule);
    let mut terms: Vec<&str> = query
        .split_whitespace()
        .filter(|term| *term != rule && exclusive.is_none_or(|prefix| !term.starts_with(prefix)))
        .collect();
    if !present {
        terms.push(rule);
    }
    terms.join(" ")
}

/// An id no other mix uses, so deleting one mix never affects another.
fn unique_id(name: &str, mixes: &[SmartPlaylist]) -> String {
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    (1..)
        .map(|number| format!("custom:{slug}-{number}"))
        .find(|id| mixes.iter().all(|mix| mix.id != *id))
        .unwrap_or_default()
}

impl MusicApp {
    /// Open the editor for an existing mix, or for a new one starting from `query`.
    pub(in crate::ui) fn edit_smart_mix(
        &mut self,
        id: Option<String>,
        query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mixes = &self.preferences.smart_playlists;
        let (name, query) = id
            .as_ref()
            .and_then(|id| mixes.iter().find(|mix| mix.id == *id))
            .map(|mix| (mix.name.clone(), mix.query.clone()))
            .unwrap_or((String::new(), query));
        self.smart_name
            .update(cx, |input, cx| input.set_value(name, window, cx));
        self.smart_query
            .update(cx, |input, cx| input.set_value(query, window, cx));
        self.open_overlay(Overlay::SmartMix(id), window, cx);
        cx.notify();
    }

    /// Enter saves the mix, and typing refreshes the preview.
    pub(in crate::ui) fn smart_mix_input(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Overlay::SmartMix(id)) = &self.overlay else {
            return;
        };
        match event {
            InputEvent::PressEnter { .. } => self.save_smart_mix(id.clone().as_deref(), window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        }
    }

    fn save_smart_mix(&mut self, id: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.smart_name.read(cx).value().trim().to_owned();
        let query = self.smart_query.read(cx).value().trim().to_owned();
        if name.is_empty() || query.is_empty() {
            return;
        }
        let mixes = &mut self.preferences.smart_playlists;
        let id = match mixes.iter_mut().find(|mix| Some(mix.id.as_str()) == id) {
            Some(mix) => {
                mix.name = name;
                mix.query = query;
                mix.id.clone()
            }
            None => {
                let id = unique_id(&name, mixes);
                mixes.push(SmartPlaylist {
                    id: id.clone(),
                    name,
                    query,
                    builtin: false,
                });
                id
            }
        };
        self.persist_modes();
        self.close_overlay(window, cx);
        self.navigate(Page::SmartPlaylist(id), window, cx);
    }

    /// The dialog's contents and the button that saves them.
    pub(in crate::ui) fn render_smart_mix(
        &self,
        id: Option<String>,
        cx: &mut Context<Self>,
    ) -> (AnyElement, AnyElement) {
        let palette = self.studio_palette();
        let query = self.smart_query.read(cx).value().to_string();
        let name = self.smart_name.read(cx).value().to_string();
        let ready = !name.trim().is_empty() && !query.trim().is_empty();
        let parsed = Query::parse(&query);
        let count = parsed.count(&self.snapshot.songs);
        let muted = cx.theme().muted_foreground;

        let mut chips = div().flex().flex_wrap().gap_2();
        for (index, (label, rule)) in RULES.into_iter().enumerate() {
            let active = query.split_whitespace().any(|term| term == rule);
            chips = chips.child(
                div()
                    .id(("smart-chip", index))
                    .role(gpui_kit::accesskit::Role::Button)
                    .aria_label(label)
                    .cursor_pointer()
                    .px_3()
                    .py(px(3.))
                    .rounded_full()
                    .border_1()
                    .border_color(if active {
                        cx.theme().primary
                    } else {
                        palette.hairline
                    })
                    .bg(if active {
                        cx.theme().primary.opacity(0.18)
                    } else {
                        palette.pill
                    })
                    .hover(|h| h.bg(palette.card_high))
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if active {
                        cx.theme().primary
                    } else {
                        cx.theme().foreground
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let next = toggle_rule(&this.smart_query.read(cx).value(), rule);
                        this.smart_query
                            .update(cx, |input, cx| input.set_value(next, window, cx));
                        cx.notify();
                    })),
            );
        }

        let field = |label: &'static str, input: &Entity<InputState>| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(muted)
                        .child(label),
                )
                .child(inputs::field(input))
        };
        let syntax = |example: &'static str, meaning: &'static str| {
            div()
                .flex()
                .gap_3()
                .child(
                    div()
                        .w(px(208.))
                        .flex_shrink_0()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_color(cx.theme().foreground)
                        .child(example),
                )
                .child(div().flex_1().min_w_0().child(meaning))
        };

        let preview: Vec<String> = self
            .snapshot
            .songs
            .iter()
            .filter(|song| parsed.matches(song))
            .take(PREVIEW)
            .map(|song| song.title.clone())
            .collect();
        let empty = query.trim().is_empty();
        let summary = if empty {
            "Pick rules above or type your own".to_owned()
        } else if preview.is_empty() {
            "No tracks match yet".to_owned()
        } else {
            format!(
                "{} · such as {}",
                count_label(count, "track"),
                preview.join(", ")
            )
        };
        let editing = id.is_some();
        let action = Button::new("confirm-smart-mix")
            .primary()
            .rounded_full()
            .label(if editing {
                "Save changes"
            } else {
                "Create smart mix"
            })
            .disabled(!ready)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.save_smart_mix(id.as_deref(), window, cx);
            }))
            .into_any_element();
        let body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .child(if editing {
                        "Edit smart mix"
                    } else {
                        "New smart mix"
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("A mix that updates itself with every track that fits its rules."),
            )
            .child(field("Name", &self.smart_name))
            .child(field("Rules", &self.smart_query))
            .child(chips)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .text_xs()
                    .text_color(muted)
                    .child(syntax("genre:jazz OR genre:blues", "either one"))
                    .child(syntax("-genre:live", "leave out"))
                    .child(syntax("artist:\"Nina Simone\"", "quotes keep spaces"))
                    .child(syntax("year>=1990 year<2000", "compare numbers"))
                    .child(syntax(
                        "added<2w  lastplayed>6m",
                        "how long ago: d, w, m, y",
                    )),
            )
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if empty || preview.is_empty() {
                        muted
                    } else {
                        palette.emerald
                    })
                    .child(summary),
            )
            .into_any_element();
        (body, action)
    }
}

#[cfg(test)]
mod tests {
    use super::{RULES, toggle_rule, unique_id};
    use mixdio_core::smart::{Query, SmartPlaylist};

    #[test]
    fn rules_toggle_and_keep_a_single_order() {
        assert_eq!(toggle_rule("", "dsd:true"), "dsd:true");
        assert_eq!(toggle_rule("jazz  dsd:true", "dsd:true"), "jazz");
        assert_eq!(
            toggle_rule("sort:plays jazz", "sort:random"),
            "jazz sort:random"
        );
        assert_eq!(toggle_rule("jazz limit:50", "limit:50"), "jazz");
        for (label, rule) in RULES {
            assert_eq!(rule.split_whitespace().count(), 1, "{label}");
            // Every offered rule is understood rather than searched for as text.
            assert!(Query::parse(rule).is_structured(), "{label}");
        }
    }

    #[test]
    fn new_mixes_never_reuse_an_id() {
        let mix = |id: &str| SmartPlaylist {
            id: id.into(),
            name: "Mix".into(),
            query: String::new(),
            builtin: false,
        };
        let mixes = [mix("custom:late-night-2"), mix("custom:late-night-1")];
        assert_eq!(unique_id("Late Night", &mixes), "custom:late-night-3");
        assert_eq!(unique_id("Other", &mixes), "custom:other-1");
    }
}
