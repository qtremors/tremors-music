// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! A dedicated, scrollable metadata editor for local audio files.
use super::*;
use crate::ui::file_tasks::FileTask;
use mixdio_core::metadata::PictureType;

impl MusicApp {
    pub(in crate::ui) fn render_metadata(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = &self.metadata else {
            if let Some(error) = &self.metadata_error {
                let song_id = match self.page {
                    Page::Metadata(id) => Some(id),
                    _ => None,
                };
                return div()
                    .px_8()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Could not open file metadata"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(error.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .when_some(song_id, |d, id| {
                                d.child(
                                    Button::new("retry-metadata-load")
                                        .primary()
                                        .label("Retry")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.metadata_error = None;
                                            this.send_library(LibraryCommand::ReadMetadata(id));
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(Button::new("metadata-error-back").label("Back").on_click(
                                cx.listener(|this, _, window, cx| this.go_back(window, cx)),
                            )),
                    )
                    .into_any_element();
            }
            return div()
                .px_8()
                .child("Opening file metadata…")
                .into_any_element();
        };
        let id = editor.document.song_id;
        let saving = editor.saving;
        let simple_pictures = editor.document.tag_type == mixdio_core::metadata::TagType::Mp4Ilst;
        let view = cx.entity().downgrade();
        let fields = editor.document.available_fields();
        let mut form = div().flex().flex_wrap().mx_neg_2();
        for (index, (field, input)) in editor
            .document
            .fields
            .iter()
            .zip(&editor.inputs)
            .enumerate()
        {
            let multiline = matches!(input, crate::ui::metadata::FieldInput::Paragraph(_));
            form = form.child(
                div()
                    .id(("metadata-field", index))
                    .w(relative(if multiline { 1. } else { 0.5 }))
                    .px_2()
                    .pb_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(field.label.clone()),
                    )
                    .child(input.element(saving, &field.label)),
            );
        }
        let mut pictures = div().flex().flex_col().gap_3();
        for (index, artwork) in editor.document.pictures.iter().enumerate() {
            let view = cx.entity().downgrade();
            let mut picture = div()
                .p_4()
                .rounded_xl()
                .bg(cx.theme().background)
                .border_1()
                .border_color(self.studio_palette().hairline)
                .flex()
                .items_center()
                .gap_4()
                .child(cover_element(artwork.preview.clone(), 72., cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            Button::new(("picture-type", index))
                                .small()
                                .rounded_full()
                                .label(format!("{:?}", artwork.picture.pic_type()))
                                .disabled(saving || simple_pictures)
                                .dropdown_menu(move |mut menu, _, _| {
                                    for kind in [
                                        PictureType::CoverFront,
                                        PictureType::CoverBack,
                                        PictureType::Leaflet,
                                        PictureType::Media,
                                        PictureType::Artist,
                                        PictureType::Band,
                                        PictureType::Composer,
                                        PictureType::Illustration,
                                        PictureType::BandLogo,
                                        PictureType::PublisherLogo,
                                        PictureType::Other,
                                        PictureType::Icon,
                                        PictureType::OtherIcon,
                                        PictureType::LeadArtist,
                                        PictureType::Conductor,
                                        PictureType::Lyricist,
                                        PictureType::RecordingLocation,
                                        PictureType::DuringRecording,
                                        PictureType::DuringPerformance,
                                        PictureType::ScreenCapture,
                                        PictureType::BrightFish,
                                    ] {
                                        let view = view.clone();
                                        menu = menu.item(
                                            PopupMenuItem::new(format!("{kind:?}")).on_click(
                                                move |_, _, cx| {
                                                    let _ = view.update(cx, |this, cx| {
                                                        if let Some(editor) = &mut this.metadata
                                                            && !editor.saving
                                                            && let Some(art) = editor
                                                                .document
                                                                .pictures
                                                                .get_mut(index)
                                                        {
                                                            art.picture.set_pic_type(kind);
                                                            editor.dirty = true;
                                                            cx.notify();
                                                        }
                                                    });
                                                },
                                            ),
                                        );
                                    }
                                    menu
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Description"),
                        )
                        .child(
                            inputs::field(&editor.picture_descriptions[index])
                                .aria_label("Artwork description")
                                .disabled(saving || simple_pictures),
                        ),
                );
            for (label, delta, icon, title) in [
                (
                    "picture-up",
                    -1_isize,
                    IconName::ChevronUp,
                    "Move artwork up",
                ),
                (
                    "picture-down",
                    1,
                    IconName::ChevronDown,
                    "Move artwork down",
                ),
            ] {
                picture = picture.child(
                    Button::new((label, index))
                        .ghost()
                        .small()
                        .rounded_full()
                        .icon(Icon::new(icon))
                        .tooltip(title)
                        .accessibility_label(title)
                        .disabled(
                            saving
                                || (delta < 0 && index == 0)
                                || (delta > 0 && index + 1 == editor.document.pictures.len()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(editor) = &mut this.metadata
                                && !editor.saving
                            {
                                let target = index.saturating_add_signed(delta);
                                if target < editor.document.pictures.len() {
                                    editor.document.pictures.swap(index, target);
                                    editor.picture_descriptions.swap(index, target);
                                    editor.dirty = true;
                                    cx.notify();
                                }
                            }
                        })),
                );
            }
            picture = picture.child(
                Button::new(("remove-picture", index))
                    .ghost()
                    .small()
                    .rounded_full()
                    .label("Remove")
                    .disabled(saving)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(editor) = &mut this.metadata
                            && !editor.saving
                            && index < editor.document.pictures.len()
                        {
                            editor.document.pictures.remove(index);
                            editor.picture_descriptions.remove(index);
                            editor.dirty = true;
                            cx.notify();
                        }
                    })),
            );
            pictures = pictures.child(picture);
        }
        let toolbar = div()
            .px_8()
            .pb_4()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(
                Button::new("save-metadata")
                    .primary()
                    .small()
                    .rounded_full()
                    .px_4()
                    .label(if saving { "Saving…" } else { "Save to file" })
                    .disabled(saving || !editor.dirty)
                    .on_click(cx.listener(|this, _, _, cx| this.save_metadata(cx))),
            )
            .child(
                Button::new("reload-metadata")
                    .small()
                    .rounded_full()
                    .label("Revert / reload")
                    .disabled(saving)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send_library(LibraryCommand::ReadMetadata(id));
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(if editor.message.is_empty() {
                        if editor.dirty {
                            "Unsaved changes".to_owned()
                        } else {
                            "Changes are written only when you save.".to_owned()
                        }
                    } else {
                        editor.message.clone()
                    }),
            );
        let palette = self.studio_palette();
        let body = div()
            .id("metadata-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_8()
            .pb(px(columns::DOCK_SPACE + 16.))
            .child(
                div()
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
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(editor.document.path.display().to_string()),
                            )
                            .when(editor.document.has_sidecar_lyrics, |d| {
                                d.child(
                                    div()
                                        .px_3()
                                        .py_2()
                                        .rounded_xl()
                                        .bg(palette.pill)
                                        .text_xs()
                                        .child(
                                            "This track has a local lyric sidecar. It takes priority over embedded lyrics during playback.",
                                        ),
                                )
                            })
                            .child(form)
                            .child(
                                div().flex().child(
                                    Button::new("add-metadata-field")
                                        .small()
                                        .rounded_full()
                                        .label("Add extended field")
                                        .disabled(saving)
                                        .dropdown_menu(move |mut menu, _, _| {
                                            for (index, (_, label)) in fields.iter().enumerate() {
                                                let view = view.clone();
                                                menu = menu.item(
                                                    PopupMenuItem::new(label.clone()).on_click(
                                                        move |_, window, cx| {
                                                            let _ = view.update(cx, |this, cx| {
                                                                this.add_metadata_field(
                                                                    index, window, cx,
                                                                )
                                                            });
                                                        },
                                                    ),
                                                );
                                            }
                                            menu
                                        }),
                                ),
                            ),
                    )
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
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .child("Embedded artwork"),
                            )
                            .when(simple_pictures, |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("This format stores cover images without picture roles or descriptions."),
                                )
                            })
                            .child(pictures)
                            .child(
                                div().flex().child(
                                    Button::new("add-metadata-picture")
                                        .small()
                                        .rounded_full()
                                        .label("Add artwork")
                                        .disabled(saving || self.picking_file)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.pick_file(FileTask::MetadataPicture(id));
                                            cx.notify();
                                        })),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Available fields depend on the file format. Audio properties are read-only. Playback pauses if this track is open or preloaded while saving."),
                    ),
            )
            .track_scroll(&self.page_scroll)
            .vertical_scrollbar(&self.page_scroll);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(body)
            .into_any_element()
    }

    pub(in crate::ui) fn render_batch_metadata(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(draft) = &self.batch_metadata else {
            return div()
                .px_8()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("No tracks selected for batch editing.")
                .into_any_element();
        };
        let palette = self.studio_palette();
        let total_count = draft.song_ids.len();
        let cue_count = self
            .snapshot
            .songs
            .iter()
            .filter(|s| draft.song_ids.contains(&s.id) && s.is_cue_track())
            .count();
        let editable_count = total_count.saturating_sub(cue_count);

        let field_cell = |label: &str, input: &Entity<InputState>| {
            div()
                .w(relative(0.5))
                .px_2()
                .pb_4()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(cx.theme().muted_foreground)
                        .child(label.to_owned()),
                )
                .child(inputs::field(input).aria_label(label.to_owned()))
        };

        let form = div()
            .flex()
            .flex_wrap()
            .mx_neg_2()
            .child(field_cell("Artist (use '; ' for multiple)", &draft.artist))
            .child(field_cell("Album", &draft.album))
            .child(field_cell("Album artist", &draft.album_artist))
            .child(field_cell("Genre (use '; ' for multiple)", &draft.genre))
            .child(field_cell("Composer", &draft.composer))
            .child(field_cell("Year / release date", &draft.year))
            .child(field_cell("Disc number", &draft.disc))
            .child(field_cell("Total discs", &draft.disc_total));

        div()
            .id("batch-metadata-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_8()
            .pb(px(columns::DOCK_SPACE + 16.))
            .child(
                div()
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
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::BOLD)
                                            .child(format!(
                                                "Editing {editable_count} local {}",
                                                if editable_count == 1 { "file" } else { "files" }
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child("Leave any field blank to keep each file's existing tag. Track titles, track numbers, artwork, and untouched tags are always preserved."),
                                    )
                                    .when(cue_count > 0, |d| {
                                        d.child(
                                            div()
                                                .text_xs()
                                                .text_color(palette.gold)
                                                .child(format!(
                                                    "{cue_count} CUE virtual track(s) in this selection will be skipped automatically."
                                                )),
                                        )
                                    }),
                            )
                            .child(form)
                            .child(
                                div()
                                    .pt_2()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(
                                        Button::new("apply-batch-metadata")
                                            .primary()
                                            .small()
                                            .rounded_full()
                                            .px_4()
                                            .label(format!("Apply to {editable_count} tracks"))
                                            .disabled(editable_count == 0)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.save_batch_metadata(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("cancel-batch-metadata")
                                            .ghost()
                                            .small()
                                            .rounded_full()
                                            .label("Cancel")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.batch_metadata = None;
                                                this.go_back(window, cx);
                                            })),
                                    ),
                            ),
                    ),
            )
            .track_scroll(&self.page_scroll)
            .vertical_scrollbar(&self.page_scroll)
            .into_any_element()
    }

    fn save_batch_metadata(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.batch_metadata.take() else {
            return;
        };
        let opt = |input: &Entity<InputState>| -> Option<String> {
            let v = input.read(cx).value().trim().to_owned();
            if v.is_empty() { None } else { Some(v) }
        };
        let patch = mixdio_core::metadata::BatchMetadataPatch {
            artist: opt(&draft.artist),
            album: opt(&draft.album),
            album_artist: opt(&draft.album_artist),
            genre: opt(&draft.genre),
            composer: opt(&draft.composer),
            year: opt(&draft.year),
            disc: opt(&draft.disc),
            disc_total: opt(&draft.disc_total),
            cover_path: None,
        };
        if patch.is_empty() {
            self.status = "No batch tag fields entered.".into();
            self.go_back(window, cx);
            return;
        }
        let (ack, release) = mpsc::channel();
        self.audio_edit_pending = true;
        self.send_audio(AudioCommand::Release(ack));
        self.status = format!(
            "Applying batch metadata to {} tracks…",
            draft.song_ids.len()
        );
        self.send_library(LibraryCommand::ApplyBatchMetadata(
            draft.song_ids,
            patch,
            Some(release),
        ));
        self.go_back(window, cx);
    }
}
