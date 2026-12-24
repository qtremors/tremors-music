// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! End-to-end integration tests for audiophile formats, CUE sheets, DSD,
//! offline EBU R128 ReplayGain, batch metadata, multi-value tags, and smart mixes.

use mixdio_core::{
    browsing::{BrowsePage, BrowseRow, build_rows},
    metadata::{BatchMetadataPatch, apply_batch_patch},
    model::{Snapshot, Song},
    playback::{
        decoder::UniversalDecoder,
        replaygain::{scan_group, write_replaygain_tags},
    },
    queue::Queue,
    scanner,
    settings::Preferences,
    smart::matches_query,
};
use std::{fs::File, io::Write, path::Path, sync::atomic::AtomicBool, time::Duration};

fn write_wav_tone(path: &Path, sample_rate: u32, bits: u16, seconds: f64, freq: f64) {
    let channels: u16 = 2;
    let total_frames = (sample_rate as f64 * seconds) as u32;
    let bytes_per_sample = (bits / 8) as u32;
    let data_bytes = total_frames * u32::from(channels) * bytes_per_sample;
    let mut f = File::create(path).unwrap();
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data_bytes).to_le_bytes()).unwrap();
    f.write_all(b"WAVE").unwrap();
    f.write_all(b"fmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
    f.write_all(&channels.to_le_bytes()).unwrap();
    f.write_all(&sample_rate.to_le_bytes()).unwrap();
    let byte_rate = sample_rate * u32::from(channels) * bytes_per_sample;
    f.write_all(&byte_rate.to_le_bytes()).unwrap();
    let block_align = channels * (bits / 8);
    f.write_all(&block_align.to_le_bytes()).unwrap();
    f.write_all(&bits.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data_bytes.to_le_bytes()).unwrap();
    for i in 0..total_frames {
        let t = i as f64 / sample_rate as f64;
        let v = (2.0 * std::f64::consts::PI * freq * t).sin() * 0.4;
        for _ in 0..channels {
            if bits == 24 {
                let s = (v * 8_388_607.0) as i32;
                let b = s.to_le_bytes();
                f.write_all(&b[0..3]).unwrap();
            } else {
                let s = (v * 32_767.0) as i16;
                f.write_all(&s.to_le_bytes()).unwrap();
            }
        }
    }
}

fn write_test_dsf(path: &Path, seconds: f64) {
    let channels = 2u32;
    let dsd_rate = 2_822_400u32; // DSD64
    let block_size = 4096u32;
    let samples_per_ch = (dsd_rate as f64 * seconds) as u64;
    let bytes_per_ch = samples_per_ch.div_ceil(8);
    let blocks = bytes_per_ch.div_ceil(u64::from(block_size));
    let data_bytes = blocks * u64::from(block_size) * u64::from(channels);
    let total_size = 28 + 52 + 12 + data_bytes;

    let mut f = File::create(path).unwrap();
    f.write_all(b"DSD ").unwrap();
    f.write_all(&28u64.to_le_bytes()).unwrap();
    f.write_all(&total_size.to_le_bytes()).unwrap();
    f.write_all(&0u64.to_le_bytes()).unwrap();

    f.write_all(b"fmt ").unwrap();
    f.write_all(&52u64.to_le_bytes()).unwrap();
    f.write_all(&1u32.to_le_bytes()).unwrap();
    f.write_all(&0u32.to_le_bytes()).unwrap();
    f.write_all(&2u32.to_le_bytes()).unwrap();
    f.write_all(&channels.to_le_bytes()).unwrap();
    f.write_all(&dsd_rate.to_le_bytes()).unwrap();
    f.write_all(&1u32.to_le_bytes()).unwrap();
    f.write_all(&samples_per_ch.to_le_bytes()).unwrap();
    f.write_all(&block_size.to_le_bytes()).unwrap();
    f.write_all(&0u32.to_le_bytes()).unwrap();

    f.write_all(b"data").unwrap();
    f.write_all(&(12 + data_bytes).to_le_bytes()).unwrap();

    let mut phase = 0.0f64;
    let inc = 2.0 * std::f64::consts::PI * 440.0 / dsd_rate as f64;
    let mut integrator = [0.0f64; 2];
    for _ in 0..blocks {
        let mut ch_blocks = vec![vec![0u8; block_size as usize]; channels as usize];
        for b in 0..block_size as usize {
            for bit in 0..8 {
                let target = phase.sin() * 0.45;
                phase += inc;
                for (ch, slot) in ch_blocks.iter_mut().enumerate() {
                    let out = if integrator[ch] >= 0.0 { 1.0 } else { -1.0 };
                    integrator[ch] += target - out;
                    if out > 0.0 {
                        slot[b] |= 1 << bit;
                    }
                }
            }
        }
        for ch in ch_blocks {
            f.write_all(&ch).unwrap();
        }
    }
}

#[test]
fn cue_sheet_scanning_deduplicates_backing_file_and_decodes_segments() {
    let dir = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let wav = dir.path().join("Concert.wav");
    write_wav_tone(&wav, 44_100, 16, 4.0, 440.0);

    let cue_path = dir.path().join("Concert.cue");
    std::fs::write(
        &cue_path,
        r#"REM GENRE Classical
REM DATE 2024
PERFORMER "Studio Orchestra"
TITLE "Live Session"
FILE "Concert.wav" WAVE
  TRACK 01 AUDIO
    TITLE "Movement I"
    PERFORMER "Studio Orchestra"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "Movement II"
    PERFORMER "Soloist; Studio Orchestra"
    INDEX 01 00:02:00
"#,
    )
    .unwrap();

    let cancel = AtomicBool::new(false);
    let report = scanner::scan(dir.path(), cache.path(), &cancel, |_| {}).unwrap();
    // Backing Concert.wav must be deduplicated; only the 2 CUE virtual tracks should appear.
    assert_eq!(report.songs.len(), 2, "expected 2 CUE virtual tracks");
    assert_eq!(report.songs[0].title, "Movement I");
    assert_eq!(report.songs[1].title, "Movement II");
    assert!(report.songs[0].is_cue_track());
    assert!(report.songs[1].is_cue_track());
    assert!((report.songs[0].duration - 2.0).abs() < 0.1);
    assert!((report.songs[1].duration - 2.0).abs() < 0.1);

    // Decode bounded second CUE segment and verify finite length (~2 seconds).
    let s1 = &report.songs[1];
    let mut dec = UniversalDecoder::open_segment(
        s1.audio_path(),
        Duration::from_secs_f64(s1.details.cue_start_secs.unwrap_or(0.0)),
        s1.details.cue_end_secs.map(Duration::from_secs_f64),
    )
    .unwrap();
    let mut count = 0usize;
    while dec.next().is_some() {
        count += 1;
    }
    let decoded_secs = count as f64 / (44_100.0 * 2.0);
    assert!(
        (decoded_secs - 2.0).abs() < 0.15,
        "CUE segment decoded {decoded_secs:.2}s instead of ~2.0s"
    );
}

#[test]
fn dsd_scanning_and_universal_decoder_work_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let dsf = dir.path().join("MasterTape.dsf");
    write_test_dsf(&dsf, 0.3);

    let song = scanner::read_song(&dsf, cache.path()).unwrap();
    assert!(song.details.is_dsd);
    assert!(song.is_hires());
    assert!(song.is_lossless());
    assert!(song.format_badge().contains("DSD"));

    let mut dec = UniversalDecoder::open(&dsf).unwrap();
    assert_eq!(dec.info().sample_rate, 88_200);
    let samples: Vec<f32> = dec.by_ref().take(4096).collect();
    assert_eq!(samples.len(), 4096);
    assert!(samples.iter().any(|s| s.abs() > 0.1));
}

#[test]
fn offline_replaygain_and_batch_metadata_preserve_untouched_tags() {
    let dir = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let track1 = dir.path().join("01.flac");
    let track2 = dir.path().join("02.flac");
    std::fs::copy(&fixture, &track1).unwrap();
    std::fs::copy(&fixture, &track2).unwrap();

    // Run offline EBU R128 ReplayGain scan and write tags.
    let cancel = AtomicBool::new(false);
    let rg = scan_group(&[track1.clone(), track2.clone()], &cancel).unwrap();
    assert_eq!(rg.len(), 2);
    assert!(rg[0].album_gain_db.is_some());
    for r in &rg {
        write_replaygain_tags(r).unwrap();
    }

    // Apply batch metadata patch across both files.
    let patch = BatchMetadataPatch {
        artist: Some("Alice; Bob".into()),
        album: Some("Studio Sessions".into()),
        genre: Some("Jazz; Ambient".into()),
        composer: Some("Miles Composer".into()),
        year: Some("2025".into()),
        ..Default::default()
    };
    apply_batch_patch(&track1, &patch, cache.path()).unwrap();
    apply_batch_patch(&track2, &patch, cache.path()).unwrap();

    let s1 = scanner::read_song(&track1, cache.path()).unwrap();
    let s2 = scanner::read_song(&track2, cache.path()).unwrap();
    assert_eq!(s1.album, "Studio Sessions");
    assert_eq!(s1.artist, "Alice; Bob");
    assert_eq!(s1.genre, "Jazz; Ambient");
    assert_eq!(s1.details.composer, "Miles Composer");
    assert_eq!(s1.year, Some(2025));
    // Title from fixture was untouched by batch patch.
    assert_eq!(s1.title, "Fixture Tone");
    // ReplayGain tags survived the batch metadata edit!
    assert!(
        s1.details.tags.contains_key("ReplayGain track")
            && s1.details.tags.contains_key("ReplayGain album"),
        "ReplayGain tags should remain present: {:?}",
        s1.details.tags
    );

    // Verify multi-value artist & genre indexing in browsing::build_rows.
    let mut snapshot = Snapshot::default();
    let mut song1 = s1;
    song1.id = 1;
    let mut song2 = s2;
    song2.id = 2;
    snapshot.songs = vec![song1.into(), song2.into()];

    let prefs = Preferences::default();
    let queue = Queue::default();
    let artist_rows = build_rows(&snapshot, &BrowsePage::Artists, "", &queue, &prefs);
    let artist_names: Vec<String> = artist_rows
        .iter()
        .filter_map(|r| match r {
            BrowseRow::Group { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect();
    assert!(artist_names.contains(&"Alice".to_owned()));
    assert!(artist_names.contains(&"Bob".to_owned()));

    let genre_rows = build_rows(&snapshot, &BrowsePage::Genres, "", &queue, &prefs);
    let genre_names: Vec<String> = genre_rows
        .iter()
        .filter_map(|r| match r {
            BrowseRow::Group { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect();
    assert!(genre_names.contains(&"Jazz".to_owned()));
    assert!(genre_names.contains(&"Ambient".to_owned()));
}

#[test]
fn smart_playlist_queries_filter_hires_and_formats() {
    let dir = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let hires_wav = dir.path().join("hires.wav");
    write_wav_tone(&hires_wav, 96_000, 24, 0.3, 440.0);
    let cd_wav = dir.path().join("cd.wav");
    write_wav_tone(&cd_wav, 44_100, 16, 0.3, 440.0);

    let hires_song: Song = scanner::read_song(&hires_wav, cache.path()).unwrap();
    let cd_song: Song = scanner::read_song(&cd_wav, cache.path()).unwrap();

    assert!(hires_song.is_hires());
    assert!(!cd_song.is_hires());
    assert!(matches_query(
        &hires_song,
        "hires:true rate>=96000 bits>=24"
    ));
    assert!(!matches_query(&cd_song, "hires:true"));
    assert!(matches_query(&cd_song, "lossless:true rg:missing"));
}

#[test]
fn changing_tags_together_leaves_every_other_tag_alone() {
    let dir = tempfile::tempdir().unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for name in [
        "tone.flac",
        "tone.mp3",
        "tone.ogg",
        "tone.wav",
        "tone-aac.m4a",
    ] {
        let fixture = fixtures.join(name);
        let file = dir.path().join(name);
        std::fs::copy(&fixture, &file).unwrap();
        let all = BatchMetadataPatch {
            artist: Some("Alice".into()),
            album: Some("Box".into()),
            album_artist: Some("Ensemble; Guests".into()),
            genre: Some("Jazz".into()),
            composer: Some("Bob".into()),
            year: Some("2021".into()),
            disc: Some("2".into()),
            disc_total: Some("3".into()),
            ..Default::default()
        };
        apply_batch_patch(&file, &all, dir.path()).unwrap();
        let before = scanner::read_song(&file, dir.path()).unwrap();
        assert_eq!(before.disc, Some(2), "{name}");
        assert_eq!(before.album_artist, "Ensemble; Guests", "{name}");

        let genre = BatchMetadataPatch {
            genre: Some("Folk; Live".into()),
            ..Default::default()
        };
        apply_batch_patch(&file, &genre, dir.path()).unwrap();
        let after = scanner::read_song(&file, dir.path()).unwrap();
        assert_eq!(after.genre, "Folk; Live", "{name}");
        assert_eq!(after.title, before.title, "{name}");
        assert_eq!(after.artist, before.artist, "{name}");
        assert_eq!(after.album, before.album, "{name}");
        assert_eq!(after.album_artist, before.album_artist, "{name}");
        assert_eq!(after.disc, before.disc, "{name}");
        assert_eq!(after.track, before.track, "{name}");
        assert_eq!(after.year, before.year, "{name}");
        assert_eq!(after.details.composer, "Bob", "{name}");

        // An empty value removes the tag.
        let cleared = BatchMetadataPatch {
            composer: Some(String::new()),
            disc: Some(String::new()),
            ..Default::default()
        };
        apply_batch_patch(&file, &cleared, dir.path()).unwrap();
        let after = scanner::read_song(&file, dir.path()).unwrap();
        assert_eq!(after.details.composer, "", "{name}");
        assert_eq!(after.disc, None, "{name}");
        assert_eq!(after.genre, "Folk; Live", "{name}");
    }
}
