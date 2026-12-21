// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Validate edits on a sibling copy, then atomically replace the original.
use super::*;
use crate::scanner::fingerprint;
use anyhow::{Context, ensure};
use lofty::{
    config::WriteOptions,
    file::AudioFile,
    tag::{ItemValue, TagExt},
};
use std::io::{Seek, SeekFrom};

pub fn save(document: &MetadataDocument) -> Result<()> {
    let path = &document.path;
    ensure!(
        !std::fs::symlink_metadata(path)?.file_type().is_symlink(),
        "The music path became a symbolic link. Reopen the editor."
    );
    ensure!(
        !std::fs::metadata(path)?.permissions().readonly(),
        "The music file is read-only"
    );
    ensure!(
        fingerprint(path) == document.stamp,
        "This file or its lyrics changed outside the editor. Reopen it before saving."
    );
    let file = lofty::read_from_path(path)?;
    let mut tag = editing_tag(&file);
    ensure!(
        tag.tag_type() == document.tag_type,
        "Tag format changed. Reopen the editor."
    );
    for field in &document.fields {
        let original = field
            .original
            .as_ref()
            .and_then(|item| item.value().text().or_else(|| item.value().locator()))
            .unwrap_or_default();
        if field.value == original {
            continue;
        }
        ensure!(
            !field.value.contains('\0'),
            "{} contains a null character",
            field.label
        );
        let is_track_disc = matches!(
            field.key,
            ItemKey::TrackNumber | ItemKey::TrackTotal | ItemKey::DiscNumber | ItemKey::DiscTotal
        );
        let value = if is_track_disc {
            field.value.trim()
        } else {
            field.value.as_str()
        };
        if !value.is_empty() && is_track_disc {
            let number = value
                .parse::<u32>()
                .with_context(|| format!("{} must be a whole number", field.label))?;
            if document.tag_type == TagType::Mp4Ilst {
                ensure!(
                    (1..=u16::MAX as u32).contains(&number),
                    "{} must be between 1 and {} in MP4/M4A files",
                    field.label,
                    u16::MAX
                );
            }
        }
        if let Some(original) = &field.original {
            let mut removed = false;
            tag.retain(|item| {
                if !removed && item == original {
                    removed = true;
                    false
                } else {
                    true
                }
            });
        }
        if value.is_empty() {
            continue;
        }
        let locator = field
            .original
            .as_ref()
            .is_some_and(|item| item.value().locator().is_some());
        let mut item = TagItem::new(
            field.key,
            if locator {
                ItemValue::Locator(value.to_owned())
            } else {
                ItemValue::Text(value.to_owned())
            },
        );
        if let Some(original) = &field.original {
            item.set_lang(*original.lang());
            item.set_description(original.description().to_owned());
        }
        ensure!(
            tag.push(item),
            "{} cannot be written in this format",
            field.label
        );
    }
    let pictures: Vec<_> = document
        .pictures
        .iter()
        .map(|a| {
            let mut picture = a.picture.clone();
            // MP4 cover atoms store image data without picture roles or descriptions.
            if document.tag_type == TagType::Mp4Ilst {
                picture.set_pic_type(PictureType::Other);
                picture.set_description(None);
            }
            picture
        })
        .collect();
    if pictures != document.original_pictures {
        while tag.picture_count() > 0 {
            tag.remove_picture(0);
        }
        for picture in &pictures {
            tag.push_picture(picture.clone());
        }
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    // Copy through the open temp handle rather than std::fs::copy(path, temp.path()), which
    // triggers ERROR_SHARING_VIOLATION on Windows because NamedTempFile keeps its handle open.
    {
        let mut source = std::fs::File::open(path).context("Cannot open music file for editing")?;
        std::io::copy(&mut source, temporary.as_file_mut())
            .context("Cannot create a working copy of the music file")?;
        if let Ok(meta) = source.metadata() {
            let _ = temporary.as_file().set_permissions(meta.permissions());
        }
    }
    temporary.as_file_mut().seek(SeekFrom::Start(0))?;
    let expected_empty = tag.is_empty();
    tag.save_to(temporary.as_file_mut(), WriteOptions::default())
        .context("Metadata could not be written; original file was kept")?;
    if expected_empty {
        if file.file_type() == lofty::file::FileType::Wav && file.tag(TagType::RiffInfo).is_some() {
            temporary.as_file_mut().seek(SeekFrom::Start(0))?;
            let _ = TagType::RiffInfo.remove_from(temporary.as_file_mut(), WriteOptions::default());
        } else if document.tag_type == TagType::Id3v2 && file.tag(TagType::Id3v1).is_some() {
            temporary.as_file_mut().seek(SeekFrom::Start(0))?;
            let _ = TagType::Id3v1.remove_from(temporary.as_file_mut(), WriteOptions::default());
        }
    }
    temporary.as_file_mut().seek(SeekFrom::Start(0))?;
    let verified = lofty::read_from(temporary.as_file_mut())
        .context("Edited file did not pass validation; original file was kept")?;
    ensure!(
        verified.file_type() == file.file_type(),
        "Edited file changed format; original file was kept"
    );
    ensure!(
        verified.properties().sample_rate() == file.properties().sample_rate()
            && verified.properties().channels() == file.properties().channels(),
        "Edited audio properties changed; original file was kept"
    );
    // Lofty removes empty ID3v2 / MP4 ilst tags from disk when all fields and pictures are cleared.
    let written = match verified.tag(document.tag_type) {
        Some(written) => Some(written),
        None if expected_empty => None,
        None => anyhow::bail!("Edited tags could not be read back"),
    };
    for field in &document.fields {
        let original = field
            .original
            .as_ref()
            .and_then(|item| item.value().text().or_else(|| item.value().locator()))
            .unwrap_or_default();
        let is_track_disc = matches!(
            field.key,
            ItemKey::TrackNumber | ItemKey::TrackTotal | ItemKey::DiscNumber | ItemKey::DiscTotal
        );
        let expected = if is_track_disc {
            field.value.trim()
        } else {
            field.value.as_str()
        };
        if field.value == original || expected.is_empty() {
            continue;
        }
        let Some(written) = written else {
            anyhow::bail!(
                "{} did not round trip in this file format; original file was kept",
                field.label
            );
        };
        let matches = written
            .items()
            .filter(|item| {
                if is_track_disc {
                    item.key() == field.key
                } else {
                    item.key() == field.key
                        || item.key().map_key(document.tag_type)
                            == field.key.map_key(document.tag_type)
                }
            })
            .filter_map(|item| item.value().text().or_else(|| item.value().locator()))
            .any(|value| {
                value == expected
                    || (field.key.is_numeric()
                        && value
                            .trim()
                            .parse::<u64>()
                            .ok()
                            .zip(expected.parse::<u64>().ok())
                            .is_some_and(|(a, b)| a == b))
            });
        ensure!(
            matches,
            "{} did not round trip in this file format; original file was kept",
            field.label
        );
    }
    if pictures != document.original_pictures {
        let written_pictures = written.map_or(&[][..], |t| t.pictures());
        ensure!(
            written_pictures.len() == pictures.len()
                && written_pictures
                    .iter()
                    .zip(&pictures)
                    .all(|(a, b)| a.data() == b.data()
                        && a.pic_type() == b.pic_type()
                        && a.description().unwrap_or_default()
                            == b.description().unwrap_or_default()),
            "Artwork could not be stored by this format; original file was kept"
        );
    }
    ensure!(
        fingerprint(path) == document.stamp,
        "File changed while saving; original file was kept"
    );
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|e| e.error).context("Cannot replace the music file. Stop playback and check folder permissions; original file was kept")?;
    Ok(())
}

/// Apply shared tag edits to a single local audio file without touching unedited fields or track numbers.
pub fn apply_batch_patch(
    path: &std::path::Path,
    patch: &BatchMetadataPatch,
    covers: &std::path::Path,
) -> Result<()> {
    if patch.is_empty() {
        return Ok(());
    }
    ensure!(
        !std::fs::symlink_metadata(path)?.file_type().is_symlink(),
        "Symbolic links are not edited in place"
    );
    ensure!(
        !std::fs::metadata(path)?.permissions().readonly(),
        "The music file is read-only"
    );
    let file = lofty::read_from_path(path)?;
    let mut tag = editing_tag(&file);
    let tag_type = tag.tag_type();

    let updates: [(ItemKey, Option<&String>, bool); 8] = [
        (ItemKey::TrackArtist, patch.artist.as_ref(), false),
        (ItemKey::AlbumTitle, patch.album.as_ref(), false),
        (ItemKey::AlbumArtist, patch.album_artist.as_ref(), false),
        (ItemKey::Genre, patch.genre.as_ref(), false),
        (ItemKey::Composer, patch.composer.as_ref(), false),
        (ItemKey::RecordingDate, patch.year.as_ref(), false),
        (ItemKey::DiscNumber, patch.disc.as_ref(), true),
        (ItemKey::DiscTotal, patch.disc_total.as_ref(), true),
    ];
    for (key, value, numeric) in updates {
        let Some(raw) = value else { continue };
        ensure!(!raw.contains('\0'), "Tag contains a null character");
        let val = if numeric { raw.trim() } else { raw.as_str() };
        if numeric && !val.is_empty() {
            val.parse::<u32>()
                .with_context(|| format!("{} must be a whole number", label(key)))?;
        }
        tag.remove_key(key);
        if !val.is_empty() && key.map_key(tag_type).is_some() {
            tag.insert_text(key, val.to_owned());
        }
    }

    if let Some(cover_path) = &patch.cover_path {
        let artwork = super::load_artwork(cover_path, covers)?;
        let mut picture = artwork.picture;
        if tag_type == TagType::Mp4Ilst {
            picture.set_pic_type(PictureType::Other);
            picture.set_description(None);
        }
        while tag.picture_count() > 0 {
            tag.remove_picture(0);
        }
        tag.push_picture(picture);
    }

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut source = std::fs::File::open(path).context("Cannot open music file for editing")?;
        std::io::copy(&mut source, temporary.as_file_mut())
            .context("Cannot create a working copy of the music file")?;
        if let Ok(meta) = source.metadata() {
            let _ = temporary.as_file().set_permissions(meta.permissions());
        }
    }
    temporary.as_file_mut().seek(SeekFrom::Start(0))?;
    tag.save_to(temporary.as_file_mut(), WriteOptions::default())
        .context("Batch metadata could not be written; original file was kept")?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(path)
        .map_err(|e| e.error)
        .context("Cannot replace music file; original file was kept")?;
    Ok(())
}
