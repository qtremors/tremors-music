// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Only the icons the app draws are embedded, because the complete catalog adds about a megabyte.

use gpui_kit::{
    AssetSource, Result, SharedString,
    assets::{Assets, icon_assets},
};
use std::borrow::Cow;

// Icons used here that the component library does not already bring. A test finds missing ones.
icon_assets!(
    AppIcons,
    [
        Activity,
        AudioLines,
        AudioWaveform,
        ChartColumn,
        Clock,
        Disc3,
        DiscAlbum,
        Download,
        Flame,
        FolderCog,
        FolderPlus,
        FolderSync,
        FolderTree,
        Gauge,
        Hash,
        Headphones,
        Image,
        ListChecks,
        ListMusic,
        Mic,
        Music,
        Repeat,
        Repeat1,
        Shuffle,
        SkipBack,
        SkipForward,
        Sparkles,
        Tag,
        TrendingUp,
        Users,
        Volume2,
        VolumeX,
        X
    ]
);

pub(super) struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match AppIcons.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(AppIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::AppAssets;
    use gpui_kit::{AssetSource, assets::IconName};
    use std::{collections::BTreeSet, path::Path};

    fn used_icons(folder: &Path, names: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                used_icons(&path, names);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                for (index, prefix) in source.match_indices("IconName::") {
                    let name: String = source[index + prefix.len()..]
                        .chars()
                        .take_while(char::is_ascii_alphanumeric)
                        .collect();
                    if name.chars().any(|c| c.is_ascii_lowercase()) || name == "X" {
                        names.insert(name);
                    }
                }
            }
        }
    }

    #[test]
    fn every_icon_in_the_source_is_embedded() {
        let mut names = BTreeSet::new();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        used_icons(&source, &mut names);
        assert!(names.len() > 40, "{names:?}");
        for name in names {
            let icon = IconName::ALL
                .iter()
                .find(|icon| format!("{icon:?}") == name)
                .unwrap_or_else(|| panic!("unknown icon {name}"));
            let asset = AppAssets.load(icon.path().as_ref());
            assert!(
                matches!(asset, Ok(Some(_))),
                "add {name} to AppIcons in ui/assets.rs"
            );
        }
    }
}
