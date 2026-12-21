// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Read native tag fields and decode artwork for the editor.
use super::*;
use crate::scanner::{self, fingerprint};
use anyhow::{Context, ensure};
use std::{io::Read, path::Path};

pub fn read(song_id: i64, path: &Path, covers: &Path) -> Result<MetadataDocument> {
    ensure!(
        !std::fs::symlink_metadata(path)?.file_type().is_symlink(),
        "Edit the original music file rather than a symbolic link"
    );
    let before = fingerprint(path);
    let file = lofty::read_from_path(path).context("Cannot open metadata")?;
    let tag = editing_tag(&file);
    let mut fields = Vec::new();
    for (name, _) in COMMON {
        let Some(key) = ItemKey::VARIANTS
            .iter()
            .copied()
            .find(|k| format!("{k:?}") == *name)
        else {
            continue;
        };
        if key.map_key(tag.tag_type()).is_none() {
            continue;
        }
        // TrackNumber/TrackTotal and DiscNumber/DiscTotal share native frame keys (TRCK/TPOS,
        // trkn/disk) in ID3v2 and MP4 but represent distinct editor fields.
        let paired_numeric = matches!(
            key,
            ItemKey::TrackNumber | ItemKey::TrackTotal | ItemKey::DiscNumber | ItemKey::DiscTotal
        );
        let duplicate_slot = if paired_numeric {
            fields.iter().any(|field: &MetadataField| field.key == key)
        } else {
            fields.iter().any(|field: &MetadataField| {
                field.key.map_key(tag.tag_type()) == key.map_key(tag.tag_type())
            })
        };
        if duplicate_slot {
            continue;
        }
        let items: Vec<_> = tag
            .items()
            .filter(|item| {
                item.key() == key
                    && item
                        .value()
                        .text()
                        .or_else(|| item.value().locator())
                        .is_some()
            })
            .cloned()
            .collect();
        if items.is_empty() {
            fields.push(MetadataField {
                key,
                label: label(key),
                value: String::new(),
                original: None,
            });
        } else {
            for item in items {
                fields.push(field(item));
            }
        }
    }
    let mut accounted: Vec<TagItem> = fields.iter().filter_map(|f| f.original.clone()).collect();
    for item in tag.items() {
        if item
            .value()
            .text()
            .or_else(|| item.value().locator())
            .is_some()
        {
            if let Some(pos) = accounted.iter().position(|existing| existing == item) {
                accounted.swap_remove(pos);
            } else {
                fields.push(field(item.clone()));
            }
        }
    }
    let pictures = tag
        .pictures()
        .iter()
        .map(|picture| {
            Ok(Artwork {
                preview: scanner::cache_cover(picture.data(), covers).ok(),
                picture: picture.clone(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        fingerprint(path) == before,
        "File changed while loading metadata. Reopen the editor."
    );
    Ok(MetadataDocument {
        song_id,
        path: path.into(),
        fields,
        pictures,
        tag_type: tag.tag_type(),
        original_pictures: tag.pictures().to_vec(),
        stamp: before,
        has_sidecar_lyrics: crate::lyrics::file::find_sidecar(path).is_some(),
    })
}

fn field(item: TagItem) -> MetadataField {
    let value = item
        .value()
        .text()
        .or_else(|| item.value().locator())
        .unwrap_or_default()
        .to_owned();
    let mut name = label(item.key());
    if !item.description().is_empty() {
        name.push_str(&format!(" · {}", item.description()));
    }
    MetadataField {
        key: item.key(),
        label: name,
        value,
        original: Some(item),
    }
}

fn read_artwork_bytes(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(20 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 20 * 1024 * 1024,
        "Artwork must be 20 MiB or smaller"
    );
    Ok(bytes)
}

pub fn cache_artwork_file(path: &Path, covers: &Path) -> Result<PathBuf> {
    let bytes = read_artwork_bytes(path)?;
    scanner::cache_cover(&bytes, covers)
}

pub fn load_artwork(path: &Path, covers: &Path) -> Result<Artwork> {
    let bytes = read_artwork_bytes(path)?;
    let preview = scanner::cache_cover(&bytes, covers)?;
    let mut picture = match Picture::from_reader(&mut std::io::Cursor::new(&bytes)) {
        Ok(picture) => picture,
        Err(_) => {
            // Convert local images unsupported by native picture tags (e.g. WebP) to PNG with
            // bounded decode limits matching scanner::cache_cover.
            let mut reader =
                image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(16_384);
            limits.max_image_height = Some(16_384);
            limits.max_alloc = Some(128 * 1024 * 1024);
            reader.limits(limits);
            let image = reader.decode()?;
            let mut png = std::io::Cursor::new(Vec::new());
            image.write_to(&mut png, image::ImageFormat::Png)?;
            ensure!(
                png.get_ref().len() <= 20 * 1024 * 1024,
                "Converted artwork exceeds 20 MiB"
            );
            png.set_position(0);
            Picture::from_reader(&mut png)?
        }
    };
    picture.set_pic_type(PictureType::CoverFront);
    Ok(Artwork {
        picture,
        preview: Some(preview),
    })
}
