// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

use mixdio_core::{library::Library, model::Snapshot, open::open, queue::Queue, scanner};
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

fn wav(path: &Path, seconds: u32) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    for _ in 0..8000 * seconds {
        writer.write_sample(100_i16).unwrap();
    }
    writer.finalize().unwrap();
}

struct Music {
    _temp: tempfile::TempDir,
    root: PathBuf,
    covers: PathBuf,
    library: Library,
}

impl Music {
    /// A library holding `Known`, next to an unknown folder `Other`.
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let covers = root.join("covers");
        for folder in ["Known", "Other", "covers"] {
            std::fs::create_dir(root.join(folder)).unwrap();
        }
        wav(&root.join("Known/1.wav"), 1);
        wav(&root.join("Known/2.wav"), 1);
        wav(&root.join("Other/2 two.wav"), 1);
        wav(&root.join("Other/10 ten.wav"), 1);
        let mut library = Library::open(&root.join("library.sqlite")).unwrap();
        scan(&mut library, &root.join("Known"), &covers);
        Self {
            _temp: temp,
            root,
            covers,
            library,
        }
    }

    fn snapshot(&self) -> Snapshot {
        self.library.snapshot().unwrap()
    }

    fn open(&self, paths: &[&str]) -> mixdio_core::open::Opened {
        let paths: Vec<_> = paths.iter().map(|path| self.root.join(path)).collect();
        open(&paths, &self.snapshot(), &self.covers)
    }
}

fn scan(library: &mut Library, folder: &Path, covers: &Path) {
    let found = scanner::scan(folder, covers, &AtomicBool::new(false), |_| {}).unwrap();
    library
        .apply_scan(folder, &found.songs, &found.seen, true)
        .unwrap();
}

fn names(songs: &[std::sync::Arc<mixdio_core::model::Song>]) -> Vec<String> {
    songs
        .iter()
        .map(|song| {
            song.path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn library_tracks_are_reused_and_others_are_read() {
    let music = Music::new();
    let opened = music.open(&["Other/10 ten.wav", "Known/2.wav", "Other/../Known/1.wav"]);
    assert_eq!(names(&opened.songs), ["10 ten.wav", "2.wav", "1.wav"]);
    assert!(opened.failed.is_empty());
    assert_eq!(opened.outside(), 1);
    assert!(opened.songs[0].is_outside());
    assert_eq!(opened.songs[0].duration.round(), 1.);
    let known = &music.snapshot().songs;
    assert!(known.iter().any(|song| song.id == opened.songs[1].id));
    // The same file is always the same track.
    assert_eq!(
        music.open(&["Other/10 ten.wav"]).songs[0].id,
        opened.songs[0].id
    );
}

#[test]
fn folders_open_in_file_order_with_their_library_tracks() {
    let music = Music::new();
    let opened = music.open(&["Other", "Known"]);
    assert_eq!(
        names(&opened.songs),
        ["2 two.wav", "10 ten.wav", "1.wav", "2.wav"]
    );
    assert_eq!(opened.outside(), 2);
}

#[test]
fn playlists_and_sheets_open_as_their_tracks() {
    let music = Music::new();
    std::fs::write(
        music.root.join("mix.m3u8"),
        "#EXTM3U\nKnown/2.wav\nOther/2 two.wav\n",
    )
    .unwrap();
    assert_eq!(
        names(&music.open(&["mix.m3u8"]).songs),
        ["2.wav", "2 two.wav"]
    );

    let album = music.root.join("Album");
    std::fs::create_dir(&album).unwrap();
    wav(&album.join("album.wav"), 4);
    std::fs::write(
        album.join("album.cue"),
        "PERFORMER \"Band\"\nTITLE \"Album\"\nFILE \"album.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"First\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Second\"\n    INDEX 01 00:02:00\n",
    )
    .unwrap();
    let titles = |paths: &[&str]| -> Vec<String> {
        let opened = music.open(paths);
        assert!(opened.failed.is_empty());
        opened.songs.iter().map(|song| song.title.clone()).collect()
    };
    assert_eq!(titles(&["Album/album.cue"]), ["First", "Second"]);
    assert_eq!(titles(&["Album"]), ["First", "Second"]);

    let mut library = Library::open(&music.root.join("library.sqlite")).unwrap();
    scan(&mut library, &album, &music.covers);
    // Now both the sheet and its audio lead to the library's tracks.
    for path in ["Album/album.cue", "Album/album.wav"] {
        let opened = music.open(&[path]);
        assert_eq!(opened.songs.len(), 2, "{path}");
        assert_eq!(opened.outside(), 0, "{path}");
        assert_eq!(opened.songs[0].title, "First");
    }
}

#[test]
fn files_without_music_are_reported() {
    let music = Music::new();
    std::fs::write(music.root.join("notes.txt"), "hello").unwrap();
    std::fs::write(music.root.join("broken.flac"), "hello").unwrap();
    std::fs::create_dir(music.root.join("Empty")).unwrap();
    let opened = music.open(&[
        "notes.txt",
        "broken.flac",
        "Empty",
        "missing.mp3",
        "Known/1.wav",
    ]);
    assert_eq!(names(&opened.songs), ["1.wav"]);
    assert_eq!(opened.failed.len(), 4);
}

#[test]
fn opened_tracks_stay_queued_until_the_library_gains_them() {
    let mut music = Music::new();
    let mut queue = Queue::default();
    queue.replace(music.open(&["Other/2 two.wav", "Known/1.wav"]).songs, 0);
    assert!(!queue.reconcile(&music.snapshot().songs));
    assert_eq!(queue.len(), 2);
    assert!(queue.current().unwrap().is_outside());

    scan(&mut music.library, &music.root.join("Other"), &music.covers);
    assert!(!queue.reconcile(&music.snapshot().songs));
    let current = queue.current().unwrap();
    assert_eq!(names(std::slice::from_ref(current)), ["2 two.wav"]);
    assert!(!current.is_outside());
}
