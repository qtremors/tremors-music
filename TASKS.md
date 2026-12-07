# Tremors Music Task Backlog

> **Version:** 0.1.3 (`ag-dev`) | **Last Updated:** 2026-12-07

Tracked findings and four release checks. Existing task IDs are retained for reference; newly audited `ag-dev` and pre-existing findings are organized by subsystem and severity.

Code paths are relative to `tremors-music-app/`. See [DEVELOPMENT.md](DEVELOPMENT.md#verification) for test commands, manual checklists, and recorded results.

## Release verification

- [ ] Check Windows rendering, display scaling, physical audio, SMTC, and installer install/upgrade/uninstall behavior.
- [ ] Check Linux physical audio, hardware rendering, Wayland, and native folder-picker portals.
- [ ] Measure startup, scanning, search/sort, scrolling, CPU, and peak memory with a large real library. Profile `browsing::build_rows`, full library snapshots, and `Queue::reconcile` before optimizing.
- [ ] After verification, produce and publish matching binaries, corresponding source, and checksums.

## Audio playback and DSP

- [x] **AUDIO-001 | Critical | Eliminate `AudioCommand::Seek` deadlock in `tremors-audio` worker.**
  - **Location:** `crates/core/src/playback/worker.rs` (`run`); `crates/core/src/playback/source.rs`.
  - **Implemented:** Replaced blocking `Player::try_seek` with worker-thread seek on a fresh `UniformSourceIterator`-wrapped decoder, keeping `device_rx`, `Stop`, `Load`, and `ReleaseForEdit` responsive and re-attaching `prepared_next`.
  - **Verified:** Workspace tests (`cargo test --workspace`), clippy (`-D warnings`). Physical device-disconnect check tracked in Release verification.

- [x] **AUDIO-002 | High | Fix seek target scaling when playback speed is not `1.0x`.**
  - **Location:** `crates/core/src/playback/worker.rs`; `crates/core/src/playback/source.rs`.
  - **Implemented:** Worker-thread seek positions the raw decoder directly using unscaled track time before `Speed` processing.
  - **Verified:** Workspace tests + code review; physical playback check tracked in Release verification.

- [x] **AUDIO-003 | High | Preserve channel phase on seek and sanitize non-finite samples before EQ.**
  - **Location:** `crates/core/src/playback/source.rs` (`TrackSource::try_seek`); `crates/core/src/playback/effects.rs` (`Biquad`, `Processor`).
  - **Implemented:** Upgraded `Biquad` to `f64`, sanitized non-finite inputs before biquads, preserved delay state across preamp/balance/unchanged-band updates, preserved interleaved channel phase on `reset_filters` / seek, handled mid-stream format changes, and extended balance to 5.1/7.1 surround L/R channels.
  - **Verified:** Added 3 unit tests in `playback::effects::tests` (`non_finite_input_does_not_latch_biquad_state`, `reset_filters_preserves_interleaved_channel_phase`, `balance_change_preserves_biquad_state_and_high_rate_dc_gain`).

- [x] **AUDIO-004 | High | Fix gapless sample-rate/channel transitions, worker cleanup, and boundary position ordering.**
  - **Location:** `crates/core/src/playback/worker.rs`; `crates/core/src/playback/source.rs`.
  - **Implemented:** Wrapped decoded sources in `UniformSourceIterator` to output format, replaced split progress atomics with a wait-free seqlock (`seq`/`token`/`micros`), and cleaned up `player`/`queue`/`active_track`/`prepared_next` on finish/stop/release.
  - **Verified:** Added `mixed_rate_and_channel_gapless_join_keeps_exact_format` unit test in `playback::source::tests`.

- [x] **AUDIO-005 | High | Fix gapless UI/audio races and sleep timer edge cases.**
  - **Location:** `crates/desktop/src/ui/runtime.rs` (`MusicApp::poll`); `crates/desktop/src/ui/playback.rs`; `crates/desktop/src/ui/timer.rs`; `crates/core/src/sleep_timer.rs`; `crates/core/src/playback.rs`.
  - **Implemented:** Synced preload on repeat toggle, reconciled `AudioEvent::Advanced` against `peek_next(true)` and `sleep_timer`, guarded unknown track duration (`None`), smoothed `Running -> Finishing` fade, used `checked_add`, kept `fade` unclamped when `finish_track == true`, and fixed ReplayGain track fallback and no-space `dB` parsing.
  - **Verified:** Extended `tests/local_features.rs` and `tests/features.rs`.

## Metadata and rich lyrics

- [x] **META-001 | Critical | Fix Windows `ERROR_SHARING_VIOLATION` in `metadata::save`.**
  - **Location:** `crates/core/src/metadata/writer.rs` (`save`); `crates/core/src/file_io.rs`.
  - **Implemented:** Stream-copied into `temporary.as_file_mut()` + `rewind()` instead of `std::fs::copy(path, temporary.path())`, preserved file permissions on overwrite, and handled bare relative paths.
  - **Verified:** Integration tests in `tests/metadata_editing.rs`; Windows runtime confirmation tracked in Release verification.

- [x] **META-002 | High | Fix empty-tag deletion, `TrackTotal`/`DiscTotal` suppression, duplicate items, and numeric/artwork edge cases.**
  - **Location:** `crates/core/src/metadata/reader.rs`; `crates/core/src/metadata/writer.rs`; `crates/core/src/metadata.rs`; `crates/core/src/service/operations.rs`.
  - **Implemented:** Handled empty read-back and legacy `RiffInfo`/`Id3v1` fallback tag removal, stopped suppressing `TrackTotal`/`DiscTotal` behind `map_key` dedup and verified by exact `ItemKey`, preserved duplicate `TagItem` copies, trimmed/validated numeric inputs (including MP4 `u16`), distinguished `"Unsynced lyrics"`, bounded WebP decode limits, and skipped full-res PNG transcode in `Command::SetArtwork`.
  - **Verified:** Added 2 integration tests in `tests/metadata_editing.rs` (`clearing_last_tag_and_paired_totals_and_trimmed_numbers_work`, `editing_one_identical_duplicate_tag_preserves_the_second_copy`).

- [x] **LYRIC-001 | High | Fix UTF-8 BOM, TTML DoS, TTML indentation whitespace, and LRC/TTML/sidecar edge cases.**
  - **Location:** `crates/core/src/lyrics.rs`; `crates/core/src/lyrics/file.rs`; `crates/core/src/scanner.rs`.
  - **Implemented:** Stripped UTF-8 BOM, added LRC fallback when `<`-prefixed text fails TTML, linearized TTML walk with `xml_depth_ok(..., 64)` pre-check, normalized XML whitespace, summed nested span offsets, merged same-time `<p>`, hardened `clock()` and LRC parsing, rejected symlink sidecars, preferred non-empty case-insensitive sidecars, and validated TTML XML regardless of extension.
  - **Verified:** Added `bom_indented_ttml_nested_spans_and_lrc_edge_cases_parse_cleanly` in `tests/rich_lyrics.rs`.

## Library and persistence

- [x] **CORE-001 | High | Prevent song and playlist ID reuse.**
  - **Location:** `crates/core/src/library.rs` (`Library::open`, `apply_scan`, `delete_playlist`); `crates/core/src/queue.rs`.
  - **Implemented:** Added transactional schema v5 migration enabling `AUTOINCREMENT` on `songs`, `playlists`, and `playlist_entries`, made `delete_playlist` transactional, and checked playlist existence in `set_artwork`.
  - **Verified:** Added `song_and_playlist_ids_are_never_reused_after_deletion` in `tests/library.rs`.

- [x] **CORE-002 | Medium | Restore watches after folder replacement and stop self-triggered/wall-clock watch failures.**
  - **Location:** `crates/core/src/service.rs` (`worker`).
  - **Implemented:** Added `DirIdentity` stale-watch invalidation, bounded retry backoff, surfaced watcher warnings, switched watcher debounce to monotonic `Instant`, cached watch config, filtered non-audio/excluded events, and suppressed self-writes.
  - **Verified:** `tests/features.rs` (`folder_watcher_imports_new_music_without_a_manual_scan`) and `tests/service.rs`.

- [x] **CORE-003 | Medium | Recover corrupt artwork caches and stabilize cover cleanup.**
  - **Location:** `crates/core/src/scanner.rs` (`scan_cached`, `cache_cover`, `cleanup_covers`).
  - **Implemented:** Added `sync_all()` to `cache_cover`, validated cached PNG header/IEND trailer/dimensions in `is_valid_cached_cover` to regenerate corrupt caches, and matched generated covers by filename in `cleanup_covers`.
  - **Verified:** Added `truncated_cached_cover_is_regenerated_on_rescan` in `tests/library.rs`.

- [x] **CORE-004 | Medium | Preserve filesystem paths losslessly.**
  - **Location:** `crates/core/src/library.rs`.
  - **Implemented:** Added lossless `encode_path`/`decode_path` (`\0u:` / `\0w:` sentinels) preserving raw Unix bytes and Windows UTF-16 code units across SQLite round trips.
  - **Verified:** Added `non_utf8_unix_paths_round_trip_without_colliding` in `tests/library.rs`.

- [x] **CORE-005 | Medium | Order shutdown saves with worker commands and harden SQLite resilience.**
  - **Location:** `crates/desktop/src/ui/runtime.rs` (`MusicApp::drop`); `crates/core/src/service.rs`; `crates/core/src/library.rs`.
  - **Implemented:** Added acknowledged `LibraryCommand::Shutdown` wired into `MusicApp::drop` with transactional `save_shutdown_state`, propagated SQLite errors via `.optional()?`, avoided unconditional schema writes on open, cached watch config, and made snapshot errors non-fatal.
  - **Verified:** Added `ordered_shutdown_flushes_session_and_preferences_after_queued_commands` in `tests/service.rs`.

- [x] **CORE-006 | High | Fix backup corruption, bloat, unbounded restore DoS, and cross-OS path mapping.**
  - **Location:** `crates/core/src/backup.rs`; `crates/core/src/library.rs` (`import_playlist`); `crates/core/src/playlist_file.rs`; `crates/core/src/service/operations.rs`.
  - **Implemented:** Skipped orphaned/missing artwork with warnings, validated `import_playlist` names, compact base64-encoded backup artwork (backward-compatible with legacy JSON byte arrays), thumbnailed restored artwork to 512×512, bounded artwork/track/warning counts, normalized `/` & `\` separators in `Restore::path`, and created `covers/`.
  - **Verified:** Added `backup_handles_missing_cover_cross_os_paths_and_legacy_byte_arrays` in `tests/curation.rs`.

- [x] **CORE-007 | High | Harden `excluded_folders`, `ImportPlaylist`, `replace_root`, M3U parsing, and large-library hot paths.**
  - **Location:** `crates/core/src/settings.rs`; `crates/core/src/scanner.rs`; `crates/core/src/service/operations.rs`; `crates/core/src/playlist_file.rs`; `crates/core/src/library.rs`; `crates/core/src/browsing.rs`; `crates/core/src/queue.rs`.
  - **Implemented:** Normalized/canonicalized `excluded_folders`, enforced `scanner::supported`/root/exclusion bounds with O(N+M) lookup in `ImportPlaylist`/`ExportPlaylist`, preserved metadata & remapped exclusions/offsets in `replace_root`, hardened M3U parsing/quoting, memoized `folder_art`, fixed `browsing` cover/sort/search bugs, optimized `Queue::reconcile`/`Song::matches`/playlist queries, and eliminated redundant snapshots after read-only commands.
  - **Verified:** Added `replace_root_preserves_metadata_and_remaps_exclusions_and_offsets` in `tests/library.rs` and updated `tests/service.rs`.

## Desktop workflows

- [x] **UI-001 | High | Make primary workflows keyboard-accessible and fix shortcut/focus-trap regressions.**
  - **Location:** `crates/desktop/src/ui/mod.rs`; `crates/desktop/src/ui/dialogs.rs`; `crates/desktop/src/ui/scrolling.rs`; `crates/desktop/src/ui/views/`.
  - **Implemented:** Stopped global `Space` from hijacking focused `Button`/`Switch`/`Checkbox` (only toggles playback when root surface holds focus), excluded `PopupMenu` from `"Player"` shortcuts, preserved modal focus restoration on Cancel/backdrop, added `.accessibility_label(...)` to all icon-only buttons, made `album-artist-link`, `player-artwork`, `track-artist`, `track-album`, and synced lyric rows keyboard-accessible, and disambiguated `collection_focus` keys.
  - **Verified:** `cargo clippy --workspace --all-targets -- -D warnings` clean; interactive screen-reader pass tracked in Release verification.

- [x] **UI-002 | Critical | Fix Windows SMTC cover URLs, refresh media metadata after tag edits, and sync Linux MPRIS volume.**
  - **Location:** `crates/desktop/src/media.rs`; `crates/desktop/src/ui/runtime.rs` (`MusicApp::poll`).
  - **Implemented:** Formatted Windows cover URLs as `file://<native path>` (stripping `\\?\`), retained RFC 8089 `Url::from_file_path` on Linux, logged `souvlaki` errors via `log::warn!`, invalidated `media_revision` on `MetadataSaved`, and synced initial Linux MPRIS volume on startup.
  - **Verified:** Build + clippy clean; live Windows SMTC & Linux MPRIS check tracked in Release verification.

- [x] **UI-004 | High | Fix empty playlist actions, RelocateFolder duplicate `InputState`, MPRIS `Quit` close guard, and editor read/save races.**
  - **Location:** `crates/desktop/src/ui/views/header.rs`; `crates/desktop/src/ui/views/library.rs`; `crates/desktop/src/ui/views/folders.rs`; `crates/desktop/src/ui/views/overlays.rs`; `crates/desktop/src/ui/runtime.rs`; `crates/desktop/src/ui/metadata.rs`; `crates/desktop/src/ui/lyric_editor.rs`.
  - **Implemented:** Kept playlist header actions & empty state visible when `count == 0`, gave `RelocateFolder` its own `relocate_path` `InputState` with Enter/disabled handling, routed `MediaControlEvent::Quit` through the close guard, added `LibraryEvent::LyricsSaved` and dirty/saving load guards, rendered Retry/Back error views when editor loads fail, and always cleared `audio_edit_pending` on metadata errors.
  - **Verified:** Workspace build, clippy, and core service tests pass.

- [x] **UI-005 | Medium | Fix lyrics highlighting, Artist Select button, backup/file-picker UI, theme contrast, and navigation/control polish.**
  - **Location:** `crates/desktop/src/ui/views/lyrics.rs`; `crates/desktop/src/ui/views/header.rs`; `crates/desktop/src/ui/theme.rs`; `crates/desktop/src/ui/backup.rs`; `crates/desktop/src/ui/file_tasks.rs`; `crates/desktop/src/ui/navigation.rs`; `crates/desktop/src/ui/playback.rs`; `crates/desktop/src/ui/views/fullscreen.rs`; `crates/desktop/src/ui/views/rows.rs`; `crates/desktop/src/ui/views/player.rs`; `crates/desktop/src/ui/views/overlays.rs`; `crates/desktop/src/startup.rs`.
  - **Implemented:** Gated word highlights on active line, hid/cleared selection on Artist Albums tab and Search, capped history & skipped deleted playlists in `go_back()`, refreshed `minimum_duration` on `BackupRestored`, replaced `Arc::as_ptr` cache key with `snapshot_revision`, protected unsaved modals from `BackupLoaded`, fixed dotted backup/M3U8 extensions & excluded-folder normalization, fixed `previous()`/`seek` on ended/unloaded tracks, darkened Light accents & `muted_foreground` for WCAG AA and added OLED surface tokens, skipped hidden chrome in fullscreen & clamped long text, made extended Comment/Lyrics multiline, fixed `shift_lyrics` overflow, rotated `startup.log`, and polished Details/row/player controls.
  - **Verified:** Workspace build and clippy clean; visual check tracked in Release verification.

## Windows backend

- [x] **WIN-001 | High | Fix refresh-rate fallback division by zero.**
  - **Location:** `third-party/gpui-pre-windows/src/vsync.rs` (`retrieve_duration`).
  - **Implemented:** Replaced `ticks_per_second / 1_000_000` with checked `u128` rational nanosecond math (`counts * 1_000_000_000 / ticks_per_second`) returning `Option<Duration>` with `DEFAULT_VSYNC_INTERVAL` fallback and unit tests.
  - **Verified:** `rustfmt --edition 2024` clean; Windows compilation & test run tracked in Release verification.

- [x] **WIN-002 | High | Fix clipboard ownership, `CF_HDROP` handle UB, IME OOM/alignment UB, and DIB overflow.**
  - **Location:** `third-party/gpui-pre-windows/src/clipboard.rs`; `third-party/gpui-pre-windows/src/platform.rs`; `third-party/gpui-pre-windows/src/events.rs`.
  - **Implemented:** Passed owned platform `HWND` on clipboard writes with 5-attempt bounded retry backoff, guarded empty clipboard buffers, fixed `read_files` to pass raw `HDROP` handle instead of `locked.ptr`, added checked arithmetic in `convert_dib_to_bmp`, trimmed `GetClipboardFormatNameW` output, allocated aligned `Vec<u16>` in `parse_ime_composition_string`, and checked signed negative returns before casting in IME cursor helpers.
  - **Verified:** `rustfmt --edition 2024` clean; Windows build & runtime check tracked in Release verification.

## Packaging, scripts, and docs

- [x] **PKG-001 | Medium | Fix installer `/D=` override, stale Windows `README.txt` & website copy, and script/manifest edge cases.**
  - **Location:** `installer/windows.nsi`; `scripts/build-windows.ps1`; `scripts/build-linux.sh`; `scripts/compile-shaders.ps1`; `crates/desktop/build.rs`; `third-party/gpui-pre-windows/build.rs`; `crates/core/Cargo.toml`; `crates/desktop/Cargo.toml`; `docs/index.html`; `docs/scripts.js`.
  - **Implemented:** Removed redundant `.onInit` `$INSTDIR` overwrite in `windows.nsi`, updated `build-windows.ps1` `README.txt` & `git ls-files -z`/`core.quotePath=false`, resolved relative `CARGO_TARGET_DIR` before `cd` & validated `version` in `build-linux.sh`, guarded missing `$sdkRoot` in `compile-shaders.ps1`, hardened prerelease semver & UNC paths in `crates/desktop/build.rs`, fixed target profile check in `gpui-pre-windows/build.rs`, inherited `repository.workspace = true` (0 Cargo manifest warnings), updated `docs/index.html` copy & `<noscript>` status, and validated GitHub URLs + bounded `Link` pagination in `docs/scripts.js`.
  - **Verified:** `bash -n`, `node --check`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), and `cargo test --workspace` (85 passed). Windows installer `/D=` check remains in Release verification.
