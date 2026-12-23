// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Music-folder management and scan diagnostics.

use super::*;

impl MusicApp {
    pub(in crate::ui) fn render_folders(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let mut inner = div()
            .w_full()
            .max_w(px(860.))
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .p_6()
                    .rounded_2xl()
                    .bg(palette.card)
                    .border_1()
                    .border_color(palette.hairline)
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Supports FLAC, ALAC, WAV, AIFF, CAF, WavPack (.wv), Monkey's Audio (.ape), DSD (.dsf/.dff), Opus, Ogg Vorbis, MP3/MP2/MP1, AAC/M4A, MKA/WebM, and CUE sheets. Scanning never modifies your files."),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("folder-add")
                                    .primary()
                                    .small()
                                    .rounded_full()
                                    .px_4()
                                    .label(if self.picking_folder {
                                        "Choosing folder…"
                                    } else {
                                        "Add music folder"
                                    })
                                    .disabled(self.scanning || self.picking_folder)
                                    .icon(Icon::new(IconName::FolderPlus))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.pick_folder();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("scan")
                                    .small()
                                    .rounded_full()
                                    .label(if self.scanning {
                                        "Scanning…"
                                    } else {
                                        "Scan folders"
                                    })
                                    .disabled(self.scanning || self.snapshot.roots.is_empty())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.start_scan();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("folder-checkup")
                                    .ghost()
                                    .small()
                                    .rounded_full()
                                    .icon(Icon::new(IconName::ListChecks))
                                    .label("Library check-up")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.navigate(Page::CheckUp, window, cx)
                                    })),
                            )
                            .when(self.scanning, |row| {
                                row.child(
                                    Button::new("cancel-scan")
                                        .small()
                                        .rounded_full()
                                        .danger()
                                        .label("Cancel scan")
                                        .on_click(cx.listener(|this, _, _, _| {
                                            this.library.cancel.store(true, Ordering::Relaxed);
                                        })),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(div().flex_1().min_w_0().child(inputs::field(&self.folder_path)))
                            .child(
                                Button::new("add-folder-path")
                                    .small()
                                    .rounded_full()
                                    .label("Add path")
                                    .disabled(self.scanning)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let path =
                                            this.folder_path.read(cx).value().trim().to_owned();
                                        if path.is_empty() {
                                            this.status = "Enter a music folder path.".into();
                                            cx.notify();
                                            return;
                                        }
                                        this.library.cancel.store(false, Ordering::Relaxed);
                                        this.scanning = true;
                                        this.send_library(LibraryCommand::AddFolderAndScan(
                                            PathBuf::from(path),
                                        ));
                                        this.folder_path.update(cx, |input, cx| {
                                            input.set_value("", window, cx)
                                        });
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        for (index, root) in self.snapshot.roots.iter().enumerate() {
            let root = root.clone();
            let edit_root = root.clone();
            inner = inner.child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .p_4()
                    .rounded_2xl()
                    .bg(palette.card)
                    .border_1()
                    .border_color(palette.hairline)
                    .child(
                        div()
                            .size(px(38.))
                            .rounded_full()
                            .bg(cx.theme().primary.opacity(0.14))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                Icon::new(IconName::Folder)
                                    .size_4()
                                    .text_color(cx.theme().primary),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .child(root.display().to_string()),
                    )
                    .child(
                        Button::new(("folder-edit", index))
                            .ghost()
                            .small()
                            .rounded_full()
                            .label("Relocate")
                            .disabled(self.scanning)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.relocate_path.update(cx, |input, cx| {
                                    input.set_value(edit_root.display().to_string(), window, cx)
                                });
                                this.open_overlay(
                                    Overlay::RelocateFolder(edit_root.clone()),
                                    window,
                                    cx,
                                );
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(("folder-remove", index))
                            .ghost()
                            .small()
                            .rounded_full()
                            .label("Remove")
                            .disabled(self.scanning)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_overlay(Overlay::RemoveFolder(root.clone()), window, cx);
                                cx.notify();
                            })),
                    ),
            );
        }
        inner = inner.child(self.render_filters(cx));
        inner = inner.child(
            div()
                .font_family(cx.theme().mono_font_family.clone())
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(format!("Library data: {}", self.paths.data.display())),
        );
        if !self.warnings.is_empty() {
            let mut warn_card = div()
                .p_5()
                .rounded_2xl()
                .bg(palette.card)
                .border_1()
                .border_color(palette.hairline)
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(palette.gold)
                        .child("Library warnings"),
                );
            for warning in &self.warnings {
                warn_card = warn_card.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(warning.clone()),
                );
            }
            inner = inner.child(warn_card);
        }
        div()
            .id("folders-content")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_8()
            .pb(px(columns::DOCK_SPACE + 16.))
            .child(inner)
            .track_scroll(&self.page_scroll)
            .vertical_scrollbar(&self.page_scroll)
            .into_any_element()
    }
}
