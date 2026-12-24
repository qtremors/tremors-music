<p align="center">
  <img src="assets/Mixdio.svg" alt="Mixdio logo" width="120" />
</p>

<h1 align="center"><a href="https://qtremors.github.io/tremors-music/">Mixdio</a></h1>

<p align="center">Your music. Your space.</p>
<p align="center">A private, native music player for Windows and Linux.</p>

<p align="center">
  <a href="https://github.com/qtremors/tremors-music/releases/latest">
    <img src="https://img.shields.io/github/v/release/qtremors/tremors-music?label=Download%20EXE&amp;color=7947bd&amp;logo=github&amp;logoColor=white" alt="Download EXE" height="32" />
  </a>
</p>

<p align="center">
  <a href="https://github.com/qtremors/tremors-music/releases"><img src="https://img.shields.io/github/downloads/qtremors/tremors-music/total?label=Total%20Downloads&amp;color=538bcc" alt="Total Downloads" /></a>
  <a href="https://github.com/qtremors/tremors-music/releases"><img src="https://img.shields.io/github/downloads/qtremors/tremors-music/latest/total?label=Latest%20Downloads&amp;color=c02860" alt="Latest Downloads" /></a>
</p>
<p align="center">
  <img src="https://img.shields.io/badge/Platforms-Windows%20%7C%20Linux-538bcc" alt="Windows and Linux" />
  <a href="LICENSE.md"><img src="https://img.shields.io/badge/License-GPL%203.0%20only-7947bd" alt="GPL v3 only" /></a>
</p>

> [!NOTE]
> **Privacy first:** Music, lyrics, playlists, and preferences stay on your device. The desktop app has no accounts, ads, telemetry, or online metadata lookups.

## Why Mixdio

Mixdio gives your local music collection a home without accounts, ads, telemetry, or cloud services. Your library stays on your device. Music files change only when you save edits in the metadata editor.

## Download

Find packages on [GitHub Releases](https://github.com/qtremors/tremors-music/releases), or build from source using the [developer guide](DEVELOPMENT.md). Open Music folders, add a folder, and choose a track after scanning.

Windows builds include a per-user installer and a portable ZIP, with corresponding source as a separate download. Windows requires Windows 10 version 1903 or newer, or Windows 11, on x64. The currently prepared release files are Windows-only. For Linux, follow the [build instructions for Debian/Ubuntu, Arch, and Fedora](DEVELOPMENT.md#linux), then the [installation guide](DEVELOPMENT.md#linux-installation). Linux builds are native tar archives and need compatible graphics, audio, and font libraries.

## Features

- **Library home:** Jump back into what you played last, and rediscover recent additions, a daily pick, records in your rotation, your artists, and your playlists, all drawn from music on your device.
- **Local library:** Browse artwork galleries for albums, artists, genres, and playlists. Filter any page with Ctrl + F. Every list can be shown as large, medium, or small covers, a list, or a compact list, sorted by up to 17 properties in either direction, with the columns you choose. Each page remembers its view.
- **Desktop layout:** Keep playback, progress, volume, favorites, lyrics, and Up next within reach in the floating dock. Fullscreen shows artwork and lyrics side by side. Use the grouped sidebar to move through your library.
- **Open anything:** Open audio files, folders, CUE sheets, and M3U playlists from your file manager or drop them on the window. They play right away, in the library or not.
- **Mini player:** Shrink Mixdio to a small window with artwork, controls, and seeking. On Windows it stays on top, and Mixdio can keep playing in the notification area after its window closes.
- **Music folders:** Browse indexed directories and subfolders, play a whole subtree, or choose folders with a native picker or typed paths. Scan incrementally, watch for changes, cancel scans, and relocate folders while retaining matching records.
- **Playback:** Pure-Rust universal audio decoding (FLAC, ALAC, WAV, AIFF, CAF, WavPack, Monkey’s Audio, DSD `.dsf`/`.dff`, Opus, Ogg Vorbis, MP3, AAC/M4A, MKA/WebM, and single-file CUE sheets), gapless preloading, Shared/Exclusive output, Rubato Sinc resampling, 64-bit Graphic & Parametric EQ with AutoEQ `.txt` import, BS2B crossfeed, preamp, balance, and 0.5–2× speed.
- **Queues and playlists:** Select tracks, albums, or whole pages with the mouse or keyboard, and drag them to playlists and the queue. Play next, add and reorder tracks, preserve duplicate entries, and create, rename, or delete playlists and offline Smart Mixes.
- **Listening history:** See what you play over a week, a month, a year, or all time, with streaks, activity by day and hour, and your top tracks, artists, and albums. It stays on your device and can be turned off or cleared.
- **Song radio:** Start a varied queue of related music from any track, and optionally keep playing similar music when a queue ends. Suggestions come only from your own library and its tags.
- **Library check-up:** Find duplicate tracks, split albums, and missing tags or artwork, then fix them with batch editing.
- **Resume listening:** Save your queue and position. Reopening restores playback paused.
- **Lyrics:** Read plain lyrics, LRC, enhanced LRC word timing, common TTML timing, and millisecond ID3 SYLT. Follow or seek by line, adjust a saved per-track offset, and edit local lyric sidecars with conflict and unsaved-edit guards.
- **Personalization:** Refined Dark Studio, true-black OLED, and Crisp Light themes, seven accents, reduced motion, artwork visibility, fullscreen playback, and keyboard shortcuts.
- **Metadata editing:** Edit standard and extended tags, embedded lyrics, and artwork in each file’s supported format, or edit the tags and cover of several files together. Saving validates a temporary copy before replacing the original; library identity and curation are retained.
- **Sleep timer:** Choose 5–90 minutes, an optional final fade, and whether to finish the current track.
- **Portable playlists:** Import UTF-8 M3U/M3U8 files and export playlists with relative paths, preserving order and repeated tracks.
- **Library tools:** Recently played tracks, local folder covers, custom artist and playlist images, folder exclusions, and a minimum-duration filter.
- **ReplayGain:** Offline EBU R128 track and album loudness scanning plus optional track or album normalization with peak limiting.
- **Backup and restore:** Save playlists, favorites, play history, preferences, and custom artwork in a local curation archive. Review restores and map a moved music folder before merging.

## Getting started

1. Open the Windows shortcut after installation, or extract the portable ZIP and run `mixdio.exe`. On Linux, run `mixdio`.
2. Open **Music folders** and add a folder with the native picker or a typed path.
3. Let the scan finish, then choose a track in Songs, Albums, or Artists.

Use the **+** beside **Playlists** to create a mix, and the playlist’s **…** menu to rename or delete it. Use Play next, and reorder your queue with buttons or drag-and-drop. The **…** menu in Up Next saves the queue as a playlist, removes repeats, clears upcoming tracks, and turns Autoplay on. Removing playlists, playlist tracks, or queue tracks can be undone with Ctrl + Z. The queue and position are saved; reopening restores playback paused. Folder watching picks up changes automatically and can be disabled. Manual rescans, scan cancellation, and folder relocation are available in Music folders.

Matching UTF-8 `.lrc`, `.ttml`, and `.txt` files take precedence over embedded lyrics, in that order. Timed lyrics highlight during playback; select a line to seek. **Lyrics → Edit lyrics** opens the local sidecar editor; **Save lyrics** writes only that sidecar. The timing controls delay or advance lyrics by 100 ms per step and save the offset for that track. TTML support covers clock-time paragraphs/spans and text; styling and frame/tick timing are not supported. To edit embedded tags, lyrics, or artwork, use **Edit metadata** in a track’s menu and choose **Save to file**. Music folders displays the local data directory; see [PRIVACY.md](PRIVACY.md) for storage and reset behavior.

Home shelves scroll horizontally with their arrow controls or a horizontal gesture; vertical scrolling moves the page. Browsing positions and search queries are restored when you return. Scrolling timed lyrics pauses automatic following; choose **Resume following** to return to the current line.

Choose **OLED** in **Settings → Appearance** for true-black surfaces. **Reduce motion** disables entry transitions. Open the clock button in the player for the sleep timer. Use **Import M3U** on All playlists and **Export M3U** within a playlist. Missing or unsupported import entries are reported under Music folders; valid entries retain their order. Exported relative paths require the music files to move with the playlist.

**Browse folders** opens the indexed directory tree; **Music folders** manages scan roots and non-destructive duration/folder filters. Scans prefer embedded covers, then `cover.jpg`, `cover.png`, `folder.jpg`, or `folder.png` beside the music. Use **Artwork** on artist and playlist pages for a local image override.

Click, Ctrl + click, and Shift + click select in every list and grid, and **Select** shows boxes to tick. A bar above the dock acts on the selection, and right-clicking opens the same actions. Drag a selection to a playlist in the sidebar or into Up Next. Folders, audio files, and M3U playlists can be dropped on the window. Selection is scoped to the current page and clears on navigation or a new search. In **Settings → DSP & EQ**, EQ, preamp, balance, crossfeed, and speed changes apply during playback; ReplayGain mode applies when a track starts. Gapless preloading yields to the sleep timer.

Use **Settings → Backup** for a `.mixdio-backup` file (legacy `.tremors-backup` archives are also accepted on restore). Restore adds playlists alongside existing ones, merges favorites and history without adding play counts twice, and optionally restores preferences. Scan your music first; map one original root to its new location if needed. Unmatched tracks are skipped and reported. Archives include local paths and custom images, exclude the music files, and are limited to 32 MiB.

### Smart mixes and search rules

Smart Mixes and search accept rules separated by spaces, and a track must fit all of them:

| Rule | Finds |
| --- | --- |
| `genre:jazz OR genre:blues` | Either one. `OR` binds tighter than a space |
| `-genre:live` | Everything except live tracks |
| `artist:"Nina Simone"` | Names with spaces. Also `album:`, `title:`, `composer:`, `format:`, and `folder:` |
| `year>=1990`, `plays>=5`, `rate>=96000`, `bits>=24`, `bitrate<192` | Numbers |
| `duration<4m`, `duration>3:30` | Lengths |
| `added<30d`, `lastplayed>6m` | Added in the last 30 days, or not heard for six months. Units are `d`, `w`, `m`, and `y` |
| `favorite:true`, `unplayed:true`, `lossless:true`, `hires:true`, `dsd:true`, `cue:true` | Properties. Use `false` for the opposite |
| `rg:missing`, `cover:missing` | Tracks without ReplayGain or artwork |
| `sort:plays`, `sort:-added`, `sort:random` | Order by `title`, `artist`, `album`, `year`, `added`, `lastplayed`, `plays`, `duration`, or a random order that changes daily. `-` reverses it |
| `limit:50` | Only the first 50 |

### Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| Space | Play / pause |
| Ctrl + Left / Right | Previous / next track |
| Left / Right | Seek 5 seconds, or move in a grid |
| Shift + Left / Right | Seek 10 seconds |
| Ctrl + Up / Down | Raise / lower volume |
| Ctrl + M | Mute / unmute |
| Ctrl + S / Ctrl + R | Shuffle / repeat |
| Ctrl + D | Favorite the playing track |
| Up / Down | Move through a list |
| Shift + Up / Down | Extend the selection |
| Ctrl + A | Select everything listed |
| Enter | Play or open the selection |
| Delete | Remove from a playlist or the queue |
| Ctrl + F | Filter this page |
| Ctrl + K, or / | Search the library |
| Ctrl + N | New playlist |
| Ctrl + Q | Show queue |
| Ctrl + L | Show lyrics |
| F11 | Toggle fullscreen player |
| Ctrl + Shift + M | Switch between the mini player and the full window |
| Ctrl + , | Open settings |
| Ctrl + Z | Undo the last removal |
| F1, or ? | Show keyboard shortcuts |
| Alt + Left / Right | Go back / forward |
| Page Up / Page Down | Scroll the current page |
| Home / End | Go to the beginning / end |
| Escape | Clear a filter or selection, close an overlay, or leave fullscreen |

Playback shortcuts are disabled while editing text. Ctrl + K, F1, F11, and Escape remain available in inputs.

### Command line

`mixdio [FILE | FOLDER | PLAYLIST]…` plays what you name. Only one Mixdio runs at a time, so further commands reach the one already open:

| Option | Action |
| --- | --- |
| `--enqueue` | Add the files to the queue instead of playing them |
| `--toggle`, `--next`, `--previous`, `--stop` | Control playback |
| `--version`, `--help` | Show the version or this list |

## Privacy

The desktop app processes music locally, with no accounts, telemetry, uploads, cloud sync, online metadata lookups, or automatic update checks. Music files change only when you explicitly save metadata; lyric sidecars change only when you choose **Save lyrics**.

Read [PRIVACY.md](PRIVACY.md) for stored data, local diagnostics, desktop integration, backup and removal, and the separate requests made by the project website.

## Community and support

- [Project website](https://qtremors.github.io/tremors-music/).
- [GitHub Issues](https://github.com/qtremors/tremors-music/issues) for bugs and feature requests.
- [Release notes](RELEASES.md), [changelog](CHANGELOG.md), and [privacy policy](PRIVACY.md).

## Credits

Mixdio is built by [Tremors](https://github.com/qtremors) with Rust and native desktop tools. Thanks to the maintainers of:

- [Rust](https://www.rust-lang.org/), [GPUI Kit](https://docs.rs/gpui-kit/) and GPUI for the desktop application.
- [SQLite](https://www.sqlite.org/) and [Rusqlite](https://docs.rs/rusqlite/) for local persistence.
- [Symphonia](https://docs.rs/symphonia/), [Rubato](https://docs.rs/rubato/), [ebur128](https://docs.rs/ebur128/) and [CPAL](https://docs.rs/cpal/) for playback, decoding, resampling, and loudness analysis.
- [Lofty](https://docs.rs/lofty/), [Notify](https://docs.rs/notify/), [zbus](https://docs.rs/zbus/), [Souvlaki](https://docs.rs/souvlaki/) and [Serde](https://serde.rs/) for metadata, folder watching, media controls and state serialization.

The website uses HTML, CSS, JavaScript, system fonts, and the project's own branding. Each dependency retains its own license. Matching source archives include dependency sources and notices; renderer and installer details are in the [third-party notices](DEVELOPMENT.md#third-party-notices).

## For developers

The Rust workspace lives in `mixdio-app/`, shared branding in `assets/`, and the static website in `docs/`. Architecture, setup, naming, builds, tests, distribution, and specialist documentation are described in [DEVELOPMENT.md](DEVELOPMENT.md).

## License

Mixdio is licensed under [GNU GPL v3 only](LICENSE.md). That document includes the full license text. Distributed derivatives must preserve notices and provide corresponding source under the GPL.

<p align="center">Made by <a href="https://github.com/qtremors">Tremors</a></p>
