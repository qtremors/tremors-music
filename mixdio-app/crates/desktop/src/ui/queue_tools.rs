// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Queue actions shared by the Up Next panel and the queue page.

use super::*;

impl MusicApp {
    pub(in crate::ui) fn remove_from_queue(&mut self, indices: &[usize]) {
        let mut indices: Vec<_> = indices
            .iter()
            .copied()
            .filter(|index| *index < self.queue.len())
            .collect();
        indices.sort_unstable();
        indices.dedup();
        let what = match indices[..] {
            [] => return,
            [index] => self
                .queue
                .get(index)
                .map(|song| song.title.clone())
                .unwrap_or_default(),
            _ => count_label(indices.len(), "track"),
        };
        self.remember_queue(format!("Removed {what} from the queue."));
        let was_playing = self.is_playing || self.loading;
        let mut current_removed = false;
        // From the end, so that earlier positions stay valid.
        for index in indices.into_iter().rev() {
            current_removed |= self.queue.remove(index);
        }
        if current_removed {
            if self.queue.is_empty() || !was_playing {
                self.stop();
            } else {
                self.load_current();
            }
        }
        self.persist_queue();
        self.queue_changed();
    }

    pub(in crate::ui) fn clear_queue(&mut self) {
        self.remember_queue("Cleared the queue.".into());
        self.queue.clear();
        self.stop();
        self.queue_changed();
    }

    fn clear_upcoming(&mut self) {
        self.remember_queue("Cleared upcoming tracks.".into());
        self.queue.clear_upcoming();
        self.persist_queue();
        self.queue_changed();
    }

    fn remove_queue_duplicates(&mut self) {
        let before = self.queue.clone();
        let removed = self.queue.remove_duplicates();
        if removed == 0 {
            self.status = "Every track in the queue is there once.".into();
            return;
        }
        let queue = std::mem::replace(&mut self.queue, before);
        self.remember_queue(format!("Removed {}.", count_label(removed, "repeat")));
        self.queue = queue;
        self.persist_queue();
        self.queue_changed();
    }

    /// What is left after the current track, such as `12 tracks · 48 min`.
    pub(in crate::ui) fn queue_remaining(&self) -> String {
        let played = self.queue.current_index().map_or(0, |index| index + 1);
        match self.queue.len().saturating_sub(played) {
            0 => "last track".into(),
            left => format!(
                "{} · {}",
                count_label(left, "track"),
                total_label(self.queue.remaining())
            ),
        }
    }

    pub(in crate::ui) fn set_autoplay(&mut self, on: bool) {
        self.preferences.autoplay = on;
        self.save_preferences();
        if on && self.queue.at_end() {
            self.extend_queue();
        }
    }

    pub(in crate::ui) fn queue_menu(&self, id: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.entity().downgrade();
        let autoplay = self.preferences.autoplay;
        let empty = self.queue.is_empty();
        Button::new(id)
            .ghost()
            .small()
            .rounded_full()
            .icon(Icon::new(IconName::Ellipsis))
            .accessibility_label("Queue actions")
            .tooltip("Queue actions")
            .dropdown_menu(move |mut menu, _, _| {
                type Handler = fn(&mut MusicApp, &mut Window, &mut Context<MusicApp>);
                let actions: [(&str, Handler); 4] = [
                    ("Save as playlist", |this, window, cx| {
                        this.playlist_name
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        this.open_overlay(Overlay::SaveQueue, window, cx);
                    }),
                    ("Remove repeats", |this, _, _| {
                        this.remove_queue_duplicates()
                    }),
                    ("Clear upcoming", |this, _, _| this.clear_upcoming()),
                    ("Clear queue", |this, _, _| this.clear_queue()),
                ];
                for (label, action) in actions {
                    let view = view.clone();
                    menu = menu.item(PopupMenuItem::new(label).disabled(empty).on_click(
                        move |_, window, cx| {
                            let _ = view.update(cx, |this, cx| {
                                action(this, window, cx);
                                cx.notify();
                            });
                        },
                    ));
                }
                let view = view.clone();
                menu.separator().item(
                    PopupMenuItem::new("Autoplay similar music")
                        .checked(autoplay)
                        .on_click(move |_, _, cx| {
                            let _ = view.update(cx, |this, cx| {
                                this.set_autoplay(!autoplay);
                                cx.notify();
                            });
                        }),
                )
            })
            .into_any_element()
    }
}
