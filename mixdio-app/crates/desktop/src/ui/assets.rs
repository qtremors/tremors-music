// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Only the icons the app draws are embedded, because the complete catalog adds about a megabyte.

use gpui_kit::{
    AssetSource, Result, SharedString,
    assets::{Assets, icon_assets},
    component::Icon,
};
use std::borrow::Cow;

// Icons used here that the component library does not already bring. A test finds missing ones.
icon_assets!(
    AppIcons,
    [
        Activity,
        AudioLines,
        AudioWaveform,
        CalendarPlus,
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
        Grid2x2,
        Grid3x3,
        Hash,
        Headphones,
        House,
        Image,
        LayoutGrid,
        LayoutList,
        ListChecks,
        ListEnd,
        ListFilter,
        ListMusic,
        ListPlus,
        ListStart,
        Mic,
        Music,
        PictureInPicture2,
        Repeat,
        Repeat1,
        Rows4,
        Shuffle,
        SkipBack,
        SkipForward,
        Sparkles,
        Tag,
        Tags,
        TrendingUp,
        Users,
        Volume,
        Volume1,
        Volume2,
        VolumeX,
        X
    ]
);

/// Filled shapes for playback controls and favorites, which read better solid than outlined.
#[derive(Clone, Copy, Debug)]
pub(super) enum Solid {
    Heart,
    Play,
    Pause,
    Previous,
    Next,
}

impl Solid {
    const ALL: [Self; 5] = [
        Self::Heart,
        Self::Play,
        Self::Pause,
        Self::Previous,
        Self::Next,
    ];

    fn path(self) -> &'static str {
        match self {
            Self::Heart => "icons/solid/heart.svg",
            Self::Play => "icons/solid/play.svg",
            Self::Pause => "icons/solid/pause.svg",
            Self::Previous => "icons/solid/previous.svg",
            Self::Next => "icons/solid/next.svg",
        }
    }

    fn svg(self) -> &'static [u8] {
        match self {
            Self::Heart => {
                br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 21.2C6.6 17.2 2 13.4 2 8.6 2 5.4 4.4 3 7.4 3 9.3 3 11 4 12 5.5 13 4 14.7 3 16.6 3 19.6 3 22 5.4 22 8.6c0 4.8-4.6 8.6-10 12.6z"/></svg>"#
            }
            Self::Play => {
                br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6.5 4.6v14.8c0 1.2 1.3 1.9 2.3 1.3l11.8-7.4c1-.6 1-2 0-2.6L8.8 3.3c-1-.6-2.3.1-2.3 1.3z"/></svg>"#
            }
            Self::Pause => {
                br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="5" y="3.5" width="5" height="17" rx="1.4"/><rect x="14" y="3.5" width="5" height="17" rx="1.4"/></svg>"#
            }
            Self::Previous => {
                br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="3.5" y="4" width="2.6" height="16" rx="1.2"/><path d="M20.5 5.6v12.8c0 1.2-1.3 1.9-2.3 1.300L8.3 13.300c-1-.6-1-2 0-2.600l9.9-6.400c1-.6 2.3.1 2.3 1.300z"/></svg>"#
            }
            Self::Next => {
                br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="17.9" y="4" width="2.6" height="16" rx="1.2"/><path d="M3.5 5.600v12.800c0 1.2 1.3 1.9 2.3 1.300l9.9-6.400c1-.6 1-2 0-2.600L5.8 4.300c-1-.6-2.3.1-2.3 1.300z"/></svg>"#
            }
        }
    }

    pub fn icon(self) -> Icon {
        Icon::empty().path(self.path())
    }
}

pub(super) struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(solid) = Solid::ALL.iter().find(|solid| solid.path() == path) {
            return Ok(Some(Cow::Borrowed(solid.svg())));
        }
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
