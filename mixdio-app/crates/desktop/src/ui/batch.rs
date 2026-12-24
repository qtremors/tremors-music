// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Editing the tags of several files together. Fields start with what the files share, and only
//! those that were changed are written, so nothing is lost where files differ.

use super::*;
use mixdio_core::metadata::BatchMetadataPatch;
use std::collections::BTreeSet;

/// Different values named in an empty field.
const NAMED: usize = 3;

type Read = fn(&Song) -> String;
type Write = fn(&mut BatchMetadataPatch) -> &mut Option<String>;

/// Every field: its label, its value in the library, and its place in the change.
const FIELDS: [(&str, Read, Write); 8] = [
    ("Artist", |s| s.artist.clone(), |p| &mut p.artist),
    ("Album", |s| s.album.clone(), |p| &mut p.album),
    (
        "Album artist",
        |s| s.album_artist.clone(),
        |p| &mut p.album_artist,
    ),
    ("Genre", |s| s.genre.clone(), |p| &mut p.genre),
    (
        "Composer",
        |s| s.details.composer.clone(),
        |p| &mut p.composer,
    ),
    ("Year or date", |s| number(s.year), |p| &mut p.year),
    ("Disc number", |s| number(s.disc), |p| &mut p.disc),
    // The library does not keep this one.
    ("Total discs", |_| String::new(), |p| &mut p.disc_total),
];
const TOTAL_DISCS: usize = FIELDS.len() - 1;

fn number(value: Option<u32>) -> String {
    value.map(|value| value.to_string()).unwrap_or_default()
}

/// What a field starts with: the shared value, or what to say about different ones.
#[derive(Debug, PartialEq)]
enum Shared {
    Same(String),
    Different(String),
}

fn shared<'a>(songs: impl Iterator<Item = &'a Song>, read: Read) -> Shared {
    let values: BTreeSet<String> = songs.map(read).collect();
    if values.len() < 2 {
        return Shared::Same(values.into_iter().next().unwrap_or_default());
    }
    let named: Vec<_> = values
        .iter()
        .take(NAMED)
        .map(|value| if value.is_empty() { "none" } else { value })
        .collect();
    let more = values.len() - named.len();
    let mut text = named.join(" · ");
    if more > 0 {
        text.push_str(&format!(" · {more} more"));
    }
    Shared::Different(text)
}

struct Field {
    input: Entity<InputState>,
    /// Shown before any change.
    original: String,
    changed: bool,
}

pub(super) struct Editor {
    /// Files that can be edited.
    songs: Vec<i64>,
    /// Tracks left out because a sheet defines them.
    skipped: usize,
    fields: Vec<Field>,
    /// The cover all files share, and how many different ones there are.
    cover: (Option<PathBuf>, usize),
    new_cover: Option<PathBuf>,
    _subscriptions: Vec<Subscription>,
}

impl Editor {
    pub fn dirty(&self) -> bool {
        self.new_cover.is_some() || self.fields.iter().any(|field| field.changed)
    }

    /// Why the changes cannot be saved yet.
    fn problem(&self, cx: &App) -> Option<String> {
        self.fields
            .iter()
            .enumerate()
            .filter(|(_, field)| field.changed)
            .find_map(|(index, field)| check(index, field.input.read(cx).value().trim()))
    }
}

/// Numbers must be whole before any file is touched.
fn check(index: usize, value: &str) -> Option<String> {
    let numeric = matches!(FIELDS[index].0, "Disc number" | "Total discs");
    (numeric && !value.is_empty() && value.parse::<u32>().is_err())
        .then(|| format!("{} must be a whole number.", FIELDS[index].0))
}

impl MusicApp {
    pub(in crate::ui) fn open_batch_editor(
        &mut self,
        ids: &[i64],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wanted: std::collections::HashSet<_> = ids.iter().collect();
        let (songs, sheets): (Vec<_>, Vec<_>) = self
            .snapshot
            .songs
            .iter()
            .filter(|song| wanted.contains(&song.id))
            .cloned()
            .partition(|song| !song.is_cue_track());
        let mut fields = Vec::new();
        let mut subscriptions = Vec::new();
        for (index, (_, read, _)) in FIELDS.iter().enumerate() {
            let (value, hint) = match shared(songs.iter().map(Arc::as_ref), *read) {
                Shared::Same(value) if index == TOTAL_DISCS => (value, "Unchanged".into()),
                Shared::Same(value) => (value, "None".into()),
                Shared::Different(text) => (String::new(), text),
            };
            let input = cx.new(|cx| {
                let mut input = InputState::new(window, cx).placeholder(hint);
                input.set_value(value.clone(), window, cx);
                input
            });
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                move |this, input, event, window, cx| match event {
                    InputEvent::Change => {
                        let value = input.read(cx).value().to_string();
                        if let Some(editor) = &mut this.batch_editor {
                            let field = &mut editor.fields[index];
                            // Once typed in, an empty field means the tag is to be removed.
                            field.changed |= value != field.original;
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.save_batch(window, cx),
                    _ => {}
                },
            ));
            fields.push(Field {
                input,
                original: value,
                changed: false,
            });
        }
        let covers: BTreeSet<_> = songs.iter().map(|song| &song.cover).collect();
        self.batch_editor = Some(Editor {
            cover: (
                covers
                    .first()
                    .filter(|_| covers.len() == 1)
                    .cloned()
                    .cloned()
                    .flatten(),
                covers.len(),
            ),
            songs: songs.iter().map(|song| song.id).collect(),
            skipped: sheets.len(),
            fields,
            new_cover: None,
            _subscriptions: subscriptions,
        });
    }

    pub(in crate::ui) fn set_batch_cover(&mut self, path: PathBuf) {
        if let Some(editor) = &mut self.batch_editor {
            editor.new_cover = Some(path);
        }
    }

    fn reset_batch_field(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.batch_editor else {
            return;
        };
        let field = &mut editor.fields[index];
        field.changed = false;
        let (input, original) = (field.input.clone(), field.original.clone());
        input.update(cx, |input, cx| input.set_value(original, window, cx));
        cx.notify();
    }

    fn save_batch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.batch_editor else {
            return;
        };
        if !editor.dirty() || editor.songs.is_empty() || editor.problem(cx).is_some() {
            return;
        }
        let mut patch = BatchMetadataPatch {
            cover_path: editor.new_cover.clone(),
            ..Default::default()
        };
        for (index, field) in editor.fields.iter().enumerate() {
            if !field.changed {
                continue;
            }
            *FIELDS[index].2(&mut patch) = Some(field.input.read(cx).value().trim().to_owned());
        }
        let songs = std::mem::take(&mut editor.songs);
        self.batch_editor = None;
        let (ack, release) = mpsc::channel();
        self.audio_edit_pending = true;
        self.send_audio(AudioCommand::Release(ack));
        self.status = format!("Saving tags to {}…", count_label(songs.len(), "file"));
        self.send_library(LibraryCommand::ApplyBatchMetadata(
            songs,
            patch,
            Some(release),
        ));
        self.go_back(window, cx);
    }

    fn batch_cover(&self, editor: &Editor, cx: &mut Context<Self>) -> Div {
        let (cover, count) = &editor.cover;
        let shown = editor.new_cover.clone().or_else(|| cover.clone());
        let note = if editor.new_cover.is_some() {
            "New cover for every file".into()
        } else if *count > 1 {
            format!("{count} different covers")
        } else if cover.is_some() {
            "Shared by every file".into()
        } else {
            "No cover".to_owned()
        };
        div()
            .flex()
            .items_center()
            .gap_4()
            .child(cover_element(shown, 96., cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(note),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("batch-cover")
                                    .small()
                                    .rounded_full()
                                    .label("Choose cover…")
                                    .disabled(self.picking_file)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.pick_file(file_tasks::FileTask::BatchCover);
                                        cx.notify();
                                    })),
                            )
                            .when(editor.new_cover.is_some(), |d| {
                                d.child(
                                    Button::new("batch-cover-reset")
                                        .ghost()
                                        .small()
                                        .rounded_full()
                                        .label("Undo")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(editor) = &mut this.batch_editor {
                                                editor.new_cover = None;
                                            }
                                            cx.notify();
                                        })),
                                )
                            }),
                    ),
            )
    }

    fn batch_field(&self, index: usize, field: &Field, cx: &mut Context<Self>) -> Div {
        let label = FIELDS[index].0;
        let emptied = field.changed && field.input.read(cx).value().trim().is_empty();
        div()
            .w(relative(0.5))
            .px_2()
            .pb_4()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if field.changed {
                                cx.theme().foreground
                            } else {
                                cx.theme().muted_foreground
                            })
                            .child(if emptied {
                                format!("{label} · will be removed")
                            } else if field.changed {
                                format!("{label} · changed")
                            } else {
                                label.to_owned()
                            }),
                    )
                    .when(field.changed, |d| {
                        d.child(
                            Button::new(("batch-reset", index))
                                .link()
                                .xsmall()
                                .label("Undo")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.reset_batch_field(index, window, cx)
                                })),
                        )
                    }),
            )
            .child(inputs::field(&field.input).aria_label(label))
    }

    pub(in crate::ui) fn render_batch_editor(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = &self.batch_editor else {
            return div().into_any_element();
        };
        let problem = editor.problem(cx);
        let palette = self.studio_palette();
        let muted = cx.theme().muted_foreground;
        let files = count_label(editor.songs.len(), "file");
        let cover = self.batch_cover(editor, cx);
        let fields: Vec<_> = editor
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| self.batch_field(index, field, cx))
            .collect();
        let intro = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .child(format!("Tags of {files}")),
            )
            .child(div().text_xs().text_color(muted).child(
                "Only fields you change are written. Emptying one removes that tag from every file. Separate several artists or genres with a semicolon.",
            ))
            .when(editor.skipped > 0, |d| {
                d.child(div().text_xs().text_color(palette.gold).child(format!(
                    "Skipping {}, which their .cue sheet describes.",
                    count_label(editor.skipped, "CUE track")
                )))
            });
        let buttons = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                Button::new("apply-batch-metadata")
                    .primary()
                    .small()
                    .rounded_full()
                    .px_4()
                    .label(format!("Save to {files}"))
                    .disabled(!editor.dirty() || editor.songs.is_empty() || problem.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.save_batch(window, cx))),
            )
            .child(
                Button::new("cancel-batch-metadata")
                    .ghost()
                    .small()
                    .rounded_full()
                    .label("Cancel")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.batch_editor = None;
                        this.go_back(window, cx);
                    })),
            )
            .children(
                problem.map(|problem| div().text_xs().text_color(cx.theme().danger).child(problem)),
            );
        let card = div()
            .w_full()
            .max_w(px(860.))
            .p_6()
            .rounded_2xl()
            .bg(palette.card)
            .border_1()
            .border_color(palette.hairline)
            .flex()
            .flex_col()
            .gap_5()
            .child(intro)
            .child(cover)
            .child(div().flex().flex_wrap().mx_neg_2().children(fields))
            .child(buttons);
        div()
            .id("batch-metadata-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_8()
            .pb(px(columns::DOCK_SPACE + 16.))
            .child(card)
            .track_scroll(&self.page_scroll)
            .vertical_scrollbar(&self.page_scroll)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // The interface toolkit exports a `test` attribute of its own.
    use core::prelude::v1::test;

    fn songs(genres: &[&str]) -> Vec<Song> {
        genres
            .iter()
            .map(|genre| Song {
                genre: (*genre).into(),
                year: Some(2024),
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn fields_show_shared_values_and_name_different_ones() {
        let read = FIELDS[3].1;
        let of = |genres: &[&str]| shared(songs(genres).iter(), read);
        assert_eq!(of(&["Jazz", "Jazz"]), Shared::Same("Jazz".into()));
        assert_eq!(of(&["", ""]), Shared::Same(String::new()));
        assert_eq!(
            of(&["Jazz", "", "Jazz"]),
            Shared::Different("none · Jazz".into())
        );
        assert_eq!(
            of(&["E", "D", "C", "B", "A"]),
            Shared::Different("A · B · C · 2 more".into())
        );
        assert_eq!(
            shared(songs(&["", ""]).iter(), FIELDS[5].1),
            Shared::Same("2024".into())
        );
    }

    #[test]
    fn every_field_has_its_own_place_in_the_change() {
        let mut patch = BatchMetadataPatch::default();
        for (label, _, write) in FIELDS {
            let place = write(&mut patch);
            assert!(place.is_none(), "{label} shares its place");
            *place = Some(label.into());
        }
        assert_eq!(patch.album_artist.as_deref(), Some("Album artist"));
        assert_eq!(patch.disc_total.as_deref(), Some("Total discs"));
    }

    #[test]
    fn numbers_are_checked_before_files_are_touched() {
        assert_eq!(check(6, "2"), None);
        assert_eq!(check(6, ""), None);
        assert!(check(6, "two").is_some());
        assert!(check(TOTAL_DISCS, "-1").is_some());
        assert_eq!(check(5, "2024-05-12"), None);
    }
}
