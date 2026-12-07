// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Confirmation dialogs, playlist selection, and track details.

use super::*;

impl MusicApp {
    pub(in crate::ui) fn render_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let overlay = self.overlay.clone()?;
        let title = match &overlay {
            Overlay::RestoreBackup => "Restore library curation",
            Overlay::SleepTimer => "Sleep timer",
            Overlay::CloseUnsaved => "Unsaved changes",
            Overlay::DiscardEdits(..) => "Unsaved changes",
            Overlay::CreatePlaylist => "New playlist",
            Overlay::RenamePlaylist(_) => "Rename playlist",
            Overlay::AddToPlaylist(_) | Overlay::AddManyToPlaylist(_) => "Add to playlist",
            Overlay::DeletePlaylist(_) => "Delete playlist",
            Overlay::RemoveFolder(_) => "Remove music folder",
            Overlay::Reset(_) => "Reset library",
            Overlay::Details(_) => "Track details",
            Overlay::RelocateFolder(_) => "Relocate music folder",
        };
        let dismiss_label = match &overlay {
            Overlay::Details(_)
            | Overlay::SleepTimer
            | Overlay::AddToPlaylist(_)
            | Overlay::AddManyToPlaylist(_) => "Close",
            _ => "Cancel",
        };
        let mut panel = div()
            .occlude()
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .child(div().absolute().inset_0().on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.close_overlay(window, cx);
                    cx.notify();
                }),
            ));
        let mut content = div()
            .id("overlay-panel")
            .role(gpui_kit::accesskit::Role::Dialog)
            .aria_label(title)
            .w(px(440.))
            .max_h((window.viewport_size().height - px(48.)).min(px(500.)))
            .overflow_y_scroll()
            .p_6()
            .rounded_xl()
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border)
            .flex()
            .flex_col()
            .gap_3();
        match overlay {
            Overlay::RestoreBackup => content = content.child(self.render_backup_review(cx)),
            Overlay::CloseUnsaved => {
                content = content
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Close without saving?"),
                    )
                    .child("Your edits have not been saved.")
                    .child(
                        Button::new("discard-and-close")
                            .danger()
                            .label("Discard edits and close")
                            .on_click(cx.listener(|this, _, window, _| {
                                this.metadata = None;
                                this.lyric_editor = None;
                                window.remove_window();
                            })),
                    );
            }
            Overlay::SleepTimer => {
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .child("Sleep timer"),
                    )
                    .child("Let your music wind down.")
                    .child(
                        Switch::new("timer-finish-track")
                            .label("Finish the current track after the timer")
                            .checked(self.timer_finish_track)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.timer_finish_track = *checked;
                                cx.notify();
                            })),
                    )
                    .child(
                        Switch::new("timer-fade")
                            .label("Fade out over the final 10 seconds")
                            .checked(self.timer_fade)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.timer_fade = *checked;
                                cx.notify();
                            })),
                    );
                let mut durations = div().flex().flex_wrap().gap_2();
                for minutes in [5, 15, 30, 45, 60, 90] {
                    durations = durations.child(
                        Button::new(("timer-minutes", minutes as usize))
                            .label(format!("{minutes} min"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_timer(minutes, window, cx)
                            })),
                    );
                }
                content = content.child(durations);
                if self.sleep_timer.is_some() {
                    content = content
                        .child(format!("Active: {}", self.timer_label))
                        .child(Button::new("cancel-timer").label("Cancel timer").on_click(
                            cx.listener(|this, _, window, cx| {
                                this.cancel_timer();
                                this.close_overlay(window, cx);
                                cx.notify();
                            }),
                        ));
                }
            }
            Overlay::DiscardEdits(page, back) => {
                content = content
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Discard unsaved changes?"),
                    )
                    .child("Your edits have not been saved.")
                    .child(
                        Button::new("discard-metadata")
                            .danger()
                            .label("Discard changes")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.metadata = None;
                                this.lyric_editor = None;
                                this.close_overlay(window, cx);
                                if back {
                                    this.go_back(window, cx);
                                } else {
                                    this.navigate(page.clone(), window, cx);
                                }
                            })),
                    );
            }
            Overlay::CreatePlaylist | Overlay::RenamePlaylist(_) => {
                let renaming = matches!(overlay, Overlay::RenamePlaylist(_));
                content = content
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .child(if renaming {
                                "Rename playlist"
                            } else {
                                "New playlist"
                            }),
                    )
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child("A place for your favorite local tracks."),
                    )
                    .child(inputs::field(&self.playlist_name))
                    .child(
                        Button::new("confirm-create-playlist")
                            .primary()
                            .label(if renaming {
                                "Save changes"
                            } else {
                                "Create playlist"
                            })
                            .disabled(self.playlist_name.read(cx).value().trim().is_empty())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_playlist(window, cx)),
                            ),
                    );
            }

            Overlay::RelocateFolder(_) => {
                let empty = self.relocate_path.read(cx).value().trim().is_empty();
                content = content
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Relocate music folder"),
                    )
                    .child("Choose the new location for this folder. Tracks found at matching relative paths keep their playlists and favorites.")
                    .child(inputs::field(&self.relocate_path))
                    .child(
                        Button::new("confirm-relocate")
                            .primary()
                            .label("Save and scan")
                            .disabled(self.scanning || empty)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_relocate_folder(window, cx)
                            })),
                    );
            }

            Overlay::Reset(all) => {
                content = content
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Reset your library?"),
                    )
                    .child("Playlists, favorites and play counts will be removed. Your music files remain untouched.")
                    .child(
                        Button::new("confirm-reset")
                            .danger()
                            .label("Reset library")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.queue.clear();
                                this.stop();
                                this.send_library(LibraryCommand::Reset(all));
                                this.close_overlay(window, cx);
                                cx.notify();
                            })),
                    );
            }
            Overlay::Details(song) => {
                let fmt_opt = |value: Option<u32>, suffix: &str| match value {
                    Some(v) => format!("{v}{suffix}"),
                    None => "—".to_owned(),
                };
                let genre = if song.genre.trim().is_empty() {
                    "—"
                } else {
                    song.genre.as_str()
                };
                content = content
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(song.title.clone()),
                    )
                    .child(format!("{} · {}", song.artist, song.album))
                    .child(song.path.display().to_string())
                    .child(format!(
                        "{} · {:.1} MiB · {}",
                        song.details.format,
                        song.details.file_size as f64 / 1048576.,
                        duration_label(song.duration)
                    ))
                    .child(format!(
                        "{} · {} · {} · {}",
                        fmt_opt(song.details.sample_rate, " Hz"),
                        fmt_opt(song.details.channels.map(u32::from), " ch"),
                        fmt_opt(song.details.bitrate, " kbps"),
                        fmt_opt(song.details.bit_depth.map(u32::from), " bit")
                    ))
                    .child(format!(
                        "Year: {} · Track: {} · Disc: {} · Genre: {}",
                        fmt_opt(song.year, ""),
                        fmt_opt(song.track, ""),
                        fmt_opt(song.disc, ""),
                        genre
                    ))
                    .child(format!("Played {} times", song.play_count));
                let id = song.id;
                content = content.child(
                    Button::new("details-edit-metadata")
                        .primary()
                        .label("Edit metadata")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_metadata(id, window, cx)
                        })),
                );
                for (key, value) in song.details.tags {
                    content = content.child(format!("{key}: {value}"));
                }
            }

            Overlay::AddToPlaylist(_) | Overlay::AddManyToPlaylist(_) => {
                let songs = match &overlay {
                    Overlay::AddToPlaylist(id) => vec![*id],
                    Overlay::AddManyToPlaylist(ids) => ids.clone(),
                    _ => unreachable!(),
                };
                content = content.child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Add to playlist"),
                );
                if self.snapshot.playlists.is_empty() {
                    content =
                        content.child("Create a playlist using the + button beside Playlists.");
                }
                for pl in &self.snapshot.playlists {
                    let id = pl.id;
                    let songs = songs.clone();
                    content = content.child(
                        Button::new(("pick-playlist", id as usize))
                            .label(pl.name.clone())
                            .w_full()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.send_library(LibraryCommand::AddManyToPlaylist(
                                    id,
                                    songs.clone(),
                                ));
                                this.close_overlay(window, cx);
                                cx.notify();
                            })),
                    );
                }
            }
            Overlay::DeletePlaylist(id) => {
                content = content
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Delete this playlist?"),
                    )
                    .child("This removes the playlist. Your music files remain untouched.")
                    .child(
                        Button::new("confirm-delete")
                            .danger()
                            .label("Delete playlist")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.send_library(LibraryCommand::DeletePlaylist(id));
                                this.close_overlay(window, cx);
                                cx.notify();
                            })),
                    );
            }
            Overlay::RemoveFolder(root) => {
                content = content
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Remove this music folder?"),
                    )
                    .child(root.display().to_string())
                    .child("Tracks unique to this folder will leave your library and playlists. Files on disk remain untouched.")
                    .child(
                        Button::new("confirm-remove-folder")
                            .danger()
                            .label("Remove folder")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.send_library(LibraryCommand::RemoveFolder(root.clone()));
                                this.close_overlay(window, cx);
                                cx.notify();
                            })),
                    );
            }
        }
        content = content.child(
            Button::new("close-overlay")
                .ghost()
                .label(dismiss_label)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_overlay(window, cx);
                    cx.notify();
                })),
        );
        let content = content
            .track_scroll(&self.overlay_scroll)
            .vertical_scrollbar(&self.overlay_scroll)
            .focus_trap("modal-focus", &self.overlay_focus)
            .into_any_element();
        let content = motion::enter(
            div().child(content),
            "dialog-enter",
            self.preferences.reduce_motion,
        );
        panel = panel.child(content);
        Some(panel.into_any_element())
    }
}
