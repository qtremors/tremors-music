# Mixdio - Developer Documentation

Architecture, repository conventions, setup, builds, and verification for the native Rust application. Run Cargo commands from `mixdio-app/`.

## Contents

- [Repository structure](#repository-structure)
- [Architecture](#architecture)
- [Technology stack](#technology-stack)
- [Runtime flow](#runtime-flow)
- [Setup and local development](#setup-and-local-development)
- [Naming and versioning](#naming-and-versioning)
- [Builds and distribution](#builds-and-distribution)
- [Final Windows build commands](#final-windows-build-commands)
- [Configuration and privacy](#configuration-and-privacy)
- [Verification](#verification)
- [Troubleshooting](#troubleshooting)
- [Third-party notices](#third-party-notices)
- [Website architecture and maintenance](#website-architecture-and-maintenance)
- [Maintenance](#maintenance)

## Repository structure

```text
tremors-music/
├── README.md                  # Product overview and getting started
├── DEVELOPMENT.md             # Architecture and developer entry point
├── CHANGELOG.md                # Version-specific user-visible changes
├── RELEASES.md                 # Public release highlights and practical guidance
├── TASKS.md                    # Known issues and unfinished work
├── LICENSE.md                  # Project license and complete GPL text
├── PRIVACY.md                  # User-facing local data and privacy policy
├── assets/                     # Canonical Mixdio.svg/.png/.ico branding
├── docs/                       # Static GitHub Pages website only
│   ├── index.html              # Product landing page
│   ├── scripts.js              # Live GitHub release metadata and statistics
│   ├── styles.css
│   └── assets/                 # Website copies of canonical branding
└── mixdio-app/           # Cargo workspace and application tooling
    ├── Cargo.toml, Cargo.lock
    ├── rust-toolchain.toml
    ├── .cargo/                 # Target configuration
    ├── crates/
    │   ├── core/               # Library, metadata, scanning, playback and state
    │   └── desktop/            # GPUI application, startup and media integration
    ├── installer/              # NSIS recipe and build-tool license notices
    ├── scripts/                # Platform packaging and shader tooling
    ├── third-party/            # Patched Windows renderer and shaders
    ├── target/                 # Ignored Cargo output
    └── dist/                   # Ignored versioned distribution artifacts
```

Root Markdown files cover the product, development, licensing, privacy, changes, and unfinished work. `README.md` introduces the app and its usage; `PRIVACY.md` explains data handling and user controls. `RELEASES.md` presents public release highlights; `CHANGELOG.md` retains version-specific development history. Architecture, checklists, builds, recorded verification results, dependency notices, and website maintenance live here. Open findings and release checks live in `TASKS.md`. The root `docs/` directory contains only the product website and its assets. Generated packages, logs, databases, and vendored packaging sources are not tracked.

## Architecture

```mermaid
flowchart LR
    UI[GPUI desktop views] --> Library[Library worker]
    UI --> Audio[Audio worker]
    UI --> Media[Desktop media controls]
    Library --> DB[SQLite]
    Library --> Scanner[Metadata scanner and folder watcher]
    Audio --> Decoder[Symphonia / CPAL / WASAPI]
    Media --> OS[Windows SMTC / Linux MPRIS]
```

`mixdio-core` owns models, persistence, scanning, browsing, lyric timing, queues, preferences, and playback services. It does not depend on the desktop crate or GPUI. `mixdio` composes those capabilities into desktop views and platform integration. Keep product behavior in core services where possible; introduce additional crates only when a concrete dependency boundary warrants one.

The desktop shell lives in `crates/desktop/src/ui/`. Keep state ownership in `mod.rs`, worker initialization and events in `runtime.rs`, playback transitions in `playback.rs`, navigation actions in `navigation.rs`, appearance mapping in `theme.rs`, editor state in `metadata.rs` and `lyric_editor.rs`, curation review in `backup.rs`, selection and its keyboard and pointer rules in `selection.rs`, menus, drag-and-drop, and everything they do in `actions.rs`, the remembered window in `window_state.rs`, files opened from the desktop in `opening.rs`, the mini player in `mini.rs`, editing several files in `batch.rs`, sound preferences in `audio_settings.rs`, native picker requests in `file_tasks.rs`, sleep-timer orchestration in `timer.rs`, shared entry transitions in `motion.rs`, scroll/focus reveal and browsing restoration in `scrolling.rs`, and modal focus ownership in `dialogs.rs`, and shared field/search/textarea geometry in `inputs.rs`. The `views/` directory separates the local library home, library lists, rows/cards, sidebar, player, lyrics, fullscreen, folders, filters, metadata forms, settings, headers, and overlays. The desktop pane keeps transport controls above the navigation toolbar; the sidebar remains visible while browsing. The dock floats over the page, so scrolling content ends with `columns::DOCK_SPACE` of room below it. Gallery columns adapt to window width. `views/mod.rs` composes those views. View methods remain private to the UI module.

`panels.rs` splits the window into regions that redraw separately. All state stays in `MusicApp`; a region is a small view that observes it and calls one of its render methods, and the root view reuses the last frame of regions that were not notified. A region that redraws also redraws every region inside it, so regions are siblings: the root draws list pages itself and gives each row and cover its own region through `MusicApp::cell`. Notify `MusicApp` for any change of state, and use `position_moved` for playback progress alone. A region needs a definite size. Reused frames keep the opacity they were drawn with, so rows are not reused while a page fades in, and they are absent from the accessibility tree, so nothing is reused while assistive technology is active. `covers.rs` counts frames per region to know which artwork is still on screen.

`core::views` defines layouts, sort keys, columns, and the orders each page offers. `Preferences::views` stores one `PageView` per `ViewKind`, and unknown values from other versions fall back to defaults. Add a sort key there once, and the menus, headings, and sorting use it. `views/view_options.rs` draws the menus, and `columns.rs` decides which columns fit.

`ui/actions.rs` is the one place for what can be done with music. A `Target` is a track, a collection, or the selection, and an `Act` is what happens to it; menus, the selection bar, dragging, and shortcuts all call `act`. Menus are built when they open. Add an action there rather than to a view, so that rows, covers, the sidebar, page headers, the dock, and Up Next gain it together. Selection stores row keys instead of positions, so it survives sorting and library changes. Buttons inside a row or cover need `rows::apart`, or a click on them also selects the row.

`core::browsing::home_sections` builds bounded album, artist, and playlist shelves from local metadata and leaves out shelves that would repeat another; `browsing::Overview` computes them with sidebar counts and playlist covers on the library worker for each changed snapshot. Recently added albums use their latest track import time, rotation ranks albums by total play count, and daily picks come from a hash of the day and the album. Home builds only the shelves and cards near the visible part of the page. `artist_albums` includes all tracks from albums containing the selected performer, including compilations, so collection navigation and track counts stay consistent. Artist pages switch presentation between those albums and the existing playable song rows.

`core::browsing::build_rows` derives visible rows from a snapshot, navigation target, queue, query, and preferences without I/O or a window. Playlist entry IDs and queue positions remain attached to rows; `song_index` maps mixed search results to playable positions. Keep these rules in core and cover changes with `crates/core/tests/browsing.rs` instead of requiring a GUI test for library selection behavior.

Snapshots, queues, and rows share tracks as `Arc<Song>`. After a command, `core::snapshot::refresh` rereads only what its `Change` names and reuses unchanged tracks, so `Snapshot::same_library` can tell the desktop to keep its rows. Name the narrowest `Change` that is true for a new command; use `Everything` when unsure. Playback progress is saved with `LibraryCommand::Position` rather than rewriting the queue. Rebuild rows with `queue_changed` after queue edits and `rebuild` when the page, query, or sort changes. Never derive totals from all tracks while rendering.

`core::listening` decides what counts as a play and summarizes history. `Tracker` follows playback positions, ignoring seeks; the desktop sends `LibraryCommand::Played` when a track counts and `LibraryCommand::Listened` when it ends. Reports use local calendar days and are computed on the library worker, as is `core::checkup::summary`; both answer with their own event instead of a snapshot. `listens` rows copy the tags so history survives removed tracks.

`core::radio` scores tracks against a seed by shared artists, genre words, and year, then samples them at random with that weight, limits tracks per artist, and spaces artists apart. `core::smart::Query` parses rules once per use. Unknown rules fall back to plain words, so new fields need a test that they are recognized. `ui/undo.rs` holds the single last removal; add an `Action` there for any new command that discards the listener's work.

`ui/covers.rs` decodes artwork at one of three display sizes, evicts the least recently shown images past a fixed budget, and cancels loads that leave the screen. Draw covers through `cover_image` instead of passing paths to `img`, which would keep full-size copies for the life of the app.

`launch/` reads the command line and keeps Mixdio to one copy per data directory. The first copy listens on a named pipe on Windows and a socket beside a lock file on Linux; later ones hand over their request and exit. `ui/opening.rs` waits a moment for requests that belong together, since file managers may start one copy per file, and `core::open` reads the files. Tracks from outside the library have negative ids, `Song::is_outside`, and live only in the queue: they are not saved, counted, or edited, and `library_ids` keeps them out of commands that need the library. `Queue::reconcile` swaps them for library tracks once their folder is added.

`native/` holds what the interface toolkit does not offer: hiding windows, keeping one on top, and the Windows notification icon, which has its own thread. The mini player is a second window on the same `MusicApp`. Code that runs on a timer must update the main window explicitly, because `update_in` uses the window that drew the app last. While a window is hidden or minimized, `rest` releases its regions and artwork.

`core::metadata` defines editable documents and format support; `metadata/reader.rs` extracts fields and artwork, while `metadata/writer.rs` validates edits and atomically replaces a sibling copy. Unchanged items, language/description information, and opaque companion data are preserved. Format-specific limitations remain explicit: ID3 stores plain lyrics in USLT; MP4 cover atoms have no image role or description. The audio worker tracks source-owned file leases and acknowledges decoder release before saving an open current or preloaded file; playback remains paused when a decoder was released. File conflicts and validation failures preserve the original and leave the editor dirty.

`core::playlist_file` parses and writes UTF-8 M3U without network fetching, preserving duplicates and resolving relative paths. `core::sleep_timer` computes deadline and fade behavior without I/O. `service/operations.rs` connects these operations to the serial library worker. Import transactions preserve existing song identity. `Library::full_snapshot` retains records hidden by preferences for internal maintenance; UI snapshots apply visibility filters. Excluded subtrees remain seen during scans so filtering never prunes curation. Folder-cover fingerprints invalidate the scanner cache when local artwork changes. Artwork overrides are cached in SQLite and protected from cleanup until removed.

Page, dialog, fullscreen, and track-cover entry transitions use stable element keys and finish after 180 ms. Polling does not restart them; the saved reduced-motion preference bypasses them. Keep transitions finite and avoid animations on every virtualized row.

Routine database work and decoding run on workers. UI polling drains events every 100 ms and repaints on change. Song lists and galleries use `uniform_list`; lyrics use variable-height `ListState` rows, with height invalidation when active styling changes. Stable scroll handles preserve page positions and independent Home shelves. row models share songs through `Arc`, and parsed current-track lyrics are cached. Shutdown attempts a synchronous playback-state save through a second connection; ordering against pending worker saves remains tracked as CORE-005 in [TASKS.md](TASKS.md#library-and-persistence).

### Library and scanning

SQLite uses WAL and foreign keys. Playlist entries have independent IDs to preserve duplicates. Track upserts preserve favorites, play counts, and dates. Fingerprints use file size, nanosecond modification time, and sidecar lyric modification time; unchanged files avoid tag and artwork parsing.

Cancelled folders do not partially replace state; missing roots retain their tracks. Traversal errors disable pruning, parse failures still mark a file seen, and symbolic-link directories are not followed. Folder relocation retains IDs at matching relative paths and rejects destination conflicts transactionally. Reset operations remove records after confirmation; music files are never modified by these operations.

`notify` watches registered folders recursively. Access events are ignored; changes debounce for 1.5 seconds with a five-second scan interval. Unavailable roots are retried. Idle watchers query only small folder and preference records. `scanner::scan_batched` skips unchanged files, reads the rest on a few threads, and hands tracks over in batches that are committed immediately. Pruning happens only after a complete scan. Artwork cleanup deletes only scanner-generated, unreferenced PNG names.

### Audio, queues, and lyrics

Symphonia and the format-specific decoders feed a 200 ms buffer that CPAL plays through WASAPI on Windows and ALSA on Linux; `playback/exclusive.rs` drives WASAPI Exclusive itself. Devices open lazily and rest after three seconds without playback. A briefly starved device recovers by itself and does not stop playback. Generation IDs discard stale responses, device errors allow reconnecting with Play, and seek errors are nonfatal. ReplayGain track gain is peak-limited independently of user volume.

Queue entries preserve duplicate identity through shuffle and reorder. Repeat one applies on completion; manual Next advances. Persistence saves IDs, permutation, cursor, and position, validates corrupted orders, and removes missing songs. Position saves run every five seconds; reopening stays paused.

`media/` turns desktop requests into one `Event` type: `mpris.rs` serves Linux MPRIS with zbus, and `windows.rs` uses Souvlaki for SMTC. The MPRIS thread sleeps until something announced changes; desktops work out the position themselves and hear only about jumps. Artwork uses encoded local file URLs. LRC supports multiple timestamps, offsets, highlighting, and seeking. Lofty supplies embedded lyrics; millisecond ID3 SYLT converts to LRC. Size-limited UTF-8 `.lrc` sidecars take precedence. MPEG-frame SYLT timestamps are not converted.

### Local data

The app uses the `Mixdio` data directory and `library.sqlite3`. Music folders shows the exact location; `MIXDIO_DATA_DIR` overrides it for isolated tests.

## Technology stack

| Area | Technology and responsibility |
| --- | --- |
| Language and build | Rust, Cargo workspace, pinned toolchain and lockfile |
| Desktop UI | GPUI Kit and GPUI, native views and virtualized lists |
| Persistence | SQLite through Rusqlite, bundled SQLite, WAL and foreign keys |
| Audio | Rodio and Symphonia for decoding, CPAL for device output |
| Metadata and artwork | Lofty and Image, local tags, embedded covers and lyrics |
| Folder updates | Notify, recursive watching and debounced incremental scans |
| Desktop integration | zbus for Linux MPRIS; Souvlaki for Windows SMTC; RFD for folder pickers |
| Packaging | PowerShell and NSIS on Windows; native shell archives on Linux |
| Website | Static HTML, CSS, JavaScript and public GitHub metadata |

Exact dependency versions live in the Cargo manifests and lockfile. The workspace patches the Windows GPUI renderer under `third-party/`; shader and licensing details are under [Third-party notices](#third-party-notices).

## Runtime flow

1. The command line is read. If Mixdio already runs with this data directory, the request goes there and the process exits.
2. Startup opens a local diagnostic log and installs an error handler. Data paths come from `AppPaths`.
3. GPUI initializes bundled assets, theme state, and keyboard bindings, then creates the desktop window.
4. The desktop composes a library worker, audio worker, and platform media controls. The library worker opens SQLite and publishes its initial snapshot.
5. Worker events update views. Search and sorting rebuild browsing state; virtualized lists draw visible items. Scans and decoding run outside the UI thread.
6. Folder watches enqueue debounced scans. Queue, position, and preferences are persisted; reopening restores playback paused.
7. Shutdown saves playback state synchronously before the process exits.

## Setup and local development

```bash
git clone https://github.com/qtremors/tremors-music.git
cd tremors-music/mixdio-app
```

`rust-toolchain.toml` and the committed `Cargo.lock` pin the toolchain and dependencies. GPUI Kit selects matching GPUI snapshots. Use `--locked` for builds and tests.

### Windows

Install Visual Studio 2022 with Desktop development with C++, a Windows SDK, and NSIS 3.11 or newer. In Developer PowerShell:

```powershell
cargo run --locked -p mixdio --target x86_64-pc-windows-msvc
.\scripts\build-windows.ps1
```

Native releases target Windows 10 version 1903 or newer and Windows 11 x64. The MSVC C runtime is statically linked. SQLite and icons are bundled. Debug Windows rendering reads shaders from development sources, so debug executables must stay in their development environment.

### Linux

Build on the Linux machine that will run the app. The commands below cover Debian/Ubuntu, Arch/Manjaro, and Fedora. These are source-build prerequisites, not a claim that every distribution has been tested. Native Linux release and hardware checks remain recorded in [TASKS.md](TASKS.md#release-verification). There are no published `.deb`, `.rpm`, AUR, Flatpak, or AppImage packages maintained by this repository.

Install [Rust through rustup](https://rust-lang.org/tools/install/), then reopen your terminal. Cargo selects the version pinned in `rust-toolchain.toml`; a distribution's default Rust package may not match it. Run the commands from `mixdio-app/` after cloning as shown above.

**Debian / Ubuntu / Mint**

```bash
sudo apt update
sudo apt install git curl ca-certificates build-essential pkg-config libasound2-dev libx11-dev libx11-xcb-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libfontconfig-dev \
  libfreetype-dev libvulkan-dev libxcb1-dev libxcb-xkb-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev
```

**Arch / Manjaro**

```bash
sudo pacman -Syu --needed git curl ca-certificates base-devel alsa-lib libx11 libxcb \
  libxkbcommon libxkbcommon-x11 wayland fontconfig freetype2 vulkan-icd-loader
```

**Fedora**

```bash
sudo dnf install git curl ca-certificates gcc gcc-c++ make pkgconf-pkg-config \
  alsa-lib-devel libX11-devel libxcb-devel libxkbcommon-devel \
  libxkbcommon-x11-devel wayland-devel fontconfig-devel freetype-devel vulkan-loader-devel
```

For other distributions, install equivalent C/C++ build tools and ALSA, X11/XCB, XKB, Wayland, Fontconfig/Freetype, and Vulkan development packages. Consult the distribution's package catalogue for names.

**Run or build**

```bash
# Run a development build.
cargo run --locked -p mixdio

# Test core, build an optimized binary, and create binary/source archives.
CARGO_BUILD_JOBS=2 bash scripts/build-linux.sh
```

The script builds for the host architecture: `x86_64` becomes `x64`, and `aarch64` becomes `arm64`. It does not cross-compile or bundle system libraries. Install the resulting archive from `dist/` using [Linux installation](#linux-installation), or run `./target/release/mixdio` directly. If `CARGO_TARGET_DIR` is set, the binary is under that directory instead.

**Desktop requirements**

Runtime needs a working Vulkan driver for your GPU, desktop fonts, ALSA, X11/XCB or Wayland with XKB, and a session D-Bus. The development packages above also provide the corresponding runtime libraries. Use your distribution's GPU driver instructions; installing the Vulkan loader alone does not install a GPU driver. On Arch, see the [Vulkan driver guide](https://wiki.archlinux.org/title/Vulkan).

For an already built archive, Rust and the compiler tools are unnecessary. Install the runtime packages using your distribution's package manager:

| Distribution | Runtime packages |
| --- | --- |
| Debian / Ubuntu / Mint | `libasound2` (or `libasound2t64` on distributions using that name), `libx11-6`, `libx11-xcb1`, `libxcb1`, `libxcb-xkb1`, `libxcb-render0`, `libxcb-shape0`, `libxcb-xfixes0`, `libxkbcommon0`, `libxkbcommon-x11-0`, `libwayland-client0`, `libwayland-cursor0`, `fontconfig`, `libfreetype6`, `libvulkan1`, `fonts-dejavu-core`, `dbus` |
| Arch / Manjaro | `alsa-lib`, `libx11`, `libxcb`, `libxkbcommon`, `libxkbcommon-x11`, `wayland`, `fontconfig`, `freetype2`, `vulkan-icd-loader`, `ttf-dejavu`, `dbus` |
| Fedora | `alsa-lib`, `libX11`, `libxcb`, `libxkbcommon`, `libxkbcommon-x11`, `libwayland-client`, `libwayland-cursor`, `fontconfig`, `freetype`, `vulkan-loader`, `dejavu-sans-fonts`, `dbus` |

For folder selection, install `xdg-desktop-portal` and the backend matching your desktop, such as `xdg-desktop-portal-gnome`, `xdg-desktop-portal-kde`, or `xdg-desktop-portal-gtk`. Package managers are `apt`, `pacman`, and `dnf` respectively. Typed folder paths work without a portal. MPRIS uses the desktop's session D-Bus. Verify X11, Wayland, hardware rendering, and physical audio using the [desktop checklist](#desktop-manual-checklist).

### Linux installation

The currently prepared release files are Windows x64. Linux users can build an archive locally using the steps above. If a matching Linux archive is listed on [GitHub Releases](https://github.com/qtremors/tremors-music/releases), the same installation steps apply. A native tar archive is not a distro package: it has no automatic dependency installation or package-manager updates.

Choose the binary archive matching `uname -m`: `linux-x64` for `x86_64`, or `linux-arm64` for `aarch64`. Its accompanying `-source.tar.gz` archive is for source code, not for launching the app. Install the runtime requirements above first. Binary compatibility depends on the build host's glibc and system libraries; when a downloaded binary is incompatible, build from source on your distribution.

From the directory containing the archive and its `.sha256` file, set `archive` to the exact downloaded filename. For a local build, change to `dist/` first:

```bash
archive='Mixdio-<version>-linux-<architecture>.tar.gz'
sha256sum -c "$archive.sha256" &&
  tar -xzf "$archive" &&
  cd "${archive%.tar.gz}" &&
  ./mixdio
```

Replace `<version>` and `<architecture>` with the filename's values. Continue only if the checksum succeeds. Run as your regular desktop user. To install for that user, close the app and run these commands from the extracted directory:

```bash
install -Dm755 mixdio "$HOME/.local/bin/mixdio"
install -Dm644 mixdio.png "$HOME/.local/share/icons/mixdio.png"
mkdir -p "$HOME/.local/share/applications"
cat > "$HOME/.local/share/applications/mixdio.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Mixdio
Comment=Your music. Your space.
Exec="$HOME/.local/bin/mixdio" %F
Icon=$HOME/.local/share/icons/mixdio.png
Terminal=false
Categories=AudioVideo;Audio;Player;
StartupWMClass=mixdio
MimeType=audio/mpeg;audio/flac;audio/x-flac;audio/wav;audio/x-wav;audio/aiff;audio/x-aiff;audio/ogg;audio/x-vorbis+ogg;audio/x-opus+ogg;audio/mp4;audio/x-m4a;audio/aac;application/x-cue;audio/x-mpegurl;inode/directory;
EOF
"$HOME/.local/bin/mixdio"
```

The app is available in your desktop's application menu. If `~/.local/bin` is on `PATH`, you can also run `mixdio` from a terminal; otherwise use the full path above. Keep the package's license and source information for redistribution. Updates use the same install commands with a newer matching archive, with the app closed.

To uninstall, close the app and remove only the installed binary, icon, and launcher:

```bash
rm -f -- "$HOME/.local/bin/mixdio" \
  "$HOME/.local/share/icons/mixdio.png" \
  "$HOME/.local/share/applications/mixdio.desktop"
```

Music and library data remain on your device. The app's Music folders view shows the data directory; `MIXDIO_DATA_DIR` can override it. For a missing shared library, launch the extracted binary from a terminal and inspect its error. Use `ldd ./mixdio` only on a locally built binary or a trusted release to identify missing dependencies. A glibc-version error requires a compatible build, not copying random shared libraries into the app folder.

### Windows GNU cross-build from Linux

Use the toolchain specified in `rust-toolchain.toml` and install MinGW-w64 with GCC/G++, headers, and binutils. Release builds embed the checked-in shaders; this build step needs no shader compiler or Wine. From `mixdio-app/`:

```bash
rustup target add x86_64-pc-windows-gnu
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc
export CXX_x86_64_pc_windows_gnu=x86_64-w64-mingw32-g++
cargo build --locked --release -p mixdio --target x86_64-pc-windows-gnu
```

The executable is `target/x86_64-pc-windows-gnu/release/mixdio.exe` relative to the workspace. Inspect DLL imports and include any required non-system runtime DLLs when packaging. The Windows packaging script uses native MSVC; a successful GNU cross-build does not establish native Windows rendering, physical audio, or SMTC behavior.

## Naming and versioning

| Area | Convention | Example |
| --- | --- | --- |
| Project branding | PascalCase product stem | `Mixdio.svg` |
| Cargo packages and executables | Lowercase kebab case | `mixdio`, `mixdio-core` |
| Rust modules and functions | Rust snake case | `startup.rs`, `scan_folder` |
| Rust types | Rust PascalCase | `AppPaths` |
| Project and technical Markdown | Uppercase descriptive names | `DEVELOPMENT.md` |
| Scripts and website files | Lowercase kebab case | `build-windows.ps1`, `index.html` |
| Distribution artifacts | Product-version-platform-architecture-kind | `Mixdio-<version>-windows-x64-setup.exe` |

`[workspace.package].version` in `Cargo.toml` is the application version source. Both crates inherit it. UI labels, logs, Windows executable resources, and packaging use Cargo's version. Keep the lockfile's local package entries aligned when explicitly changing versions. Public product pages avoid fixed release labels; the website obtains published release metadata from GitHub. Rust desktop packaging has no Android version-code field.

## Builds and distribution

Windows packaging runs core tests, builds an optimized MSVC release, and invokes NSIS. `-SkipTests` is available after an unchanged successful test run. `build-installer.ps1` can package an existing x64 GUI payload without rebuilding Rust; its inputs are the executable, `LICENSE.md`, and `NSIS-LICENSES.txt`. Changes to repository documentation do not require recompiling the app or regenerating the installer. Linux packaging builds a native release by default; optional debug packages carry a `-debug` suffix.

### Final Windows build commands

Install the [Windows prerequisites](#windows), including Rust, Visual Studio's C++ tools and Windows SDK, and NSIS 3.11 or newer. Open **Developer PowerShell for Visual Studio 2022** in the repository root. If using portable NSIS, add the directory containing `makensis.exe` to that shell's `PATH` first. The installer script also recognizes NSIS installed under `Program Files (x86)\NSIS`.

Run these steps in order. Each failed check stops the sequence before packaging:

```powershell
Set-Location .\mixdio-app
$env:CARGO_BUILD_JOBS = '2'

# Check formatting, then compile and lint every workspace target.
cargo fmt --all -- --check
if ($LASTEXITCODE -ne 0) { throw 'Formatting check failed.' }

cargo clippy --locked --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings
if ($LASTEXITCODE -ne 0) { throw 'Clippy failed.' }

# Run core tests before creating any release packages.
cargo test --locked -p mixdio-core --target x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) { throw 'Core tests failed.' }

# Build the optimized app, installer, portable ZIP, source ZIP, and checksums.
.\scripts\build-windows.ps1 -SkipTests
```

`-SkipTests` avoids repeating the successful test step immediately above. The script still builds the release executable, includes matching dependency sources, and runs NSIS. For a normal build without the separate preflight checks, `.\scripts\build-windows.ps1` runs core tests itself before compiling and packaging.

The uncompressed application is `mixdio-app/target/x86_64-pc-windows-msvc/release/mixdio.exe` relative to the repository root. The installer, portable ZIP, source ZIP, and their checksum files are written to `mixdio-app/dist/`. The standalone executable is larger than the compressed installer.

After packaging, verify the generated checksums from `mixdio-app/`:

```powershell
Get-ChildItem .\dist\*.sha256 | ForEach-Object {
    $record = (Get-Content -LiteralPath $_.FullName -Raw).Trim() -split '\s+', 2
    $artifact = Join-Path $_.DirectoryName $record[1]
    if ((Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash -ne $record[0]) {
        throw "Checksum mismatch: $artifact"
    }
}
```

Complete the [desktop](#desktop-manual-checklist) and [installer](#windows-installer-checklist) checks before publishing. Compare the Cargo version, executable version, package names, changelog, and release notes, and keep the matching source ZIP and checksums beside the binary downloads. These commands generate local files; they do not publish a release or create Git tags.

### Optional clean Windows build

A clean build discards cached release compilation and takes longer. Use it when specifically validating a fresh build, rather than for ordinary documentation changes. From `mixdio-app/`, run this **before** the final-build sequence above, skipping its `Set-Location` line because you are already in that directory:

```powershell
cargo clean --release --target x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) { throw 'Release cleanup failed.' }
```

For native Linux builds and archives, use the [Linux build instructions](#linux) on the intended Linux build host. The Windows script produces Windows x64 packages.

### Generated packages

Release output under `mixdio-app/dist/`:

| Platform | Artifact |
| --- | --- |
| Windows installer | `Mixdio-<version>-windows-x64-setup.exe` |
| Windows portable | `Mixdio-<version>-windows-x64-portable.zip` |
| Windows corresponding source | `Mixdio-<version>-windows-x64-source.zip` |
| Linux x64 | `Mixdio-<version>-linux-x64.tar.gz` |
| Linux ARM64 | `Mixdio-<version>-linux-arm64.tar.gz` |
| Linux corresponding source | `Mixdio-<version>-linux-<architecture>-source.tar.gz` |
| Integrity | Matching `.sha256` file beside each artifact |

The installer installs per user, creates shortcuts and an uninstall entry, and retains library data on removal. It can also offer Mixdio in the **Open with** list of the formats it plays, without changing defaults; a test compares that list with the extensions the scanner reads. The Windows installer contains only the application, license, source information, and NSIS notices. Project and developer Markdown files are not installed. Portable and Linux archives also include the root documentation. `SOURCE.txt` identifies the exact matching source archive and release location. Windows installer and portable packages share one source archive; Linux packages have their own matching source archive. Source archives include the exact local application source, including uncommitted edits, lockfile, scripts, patched renderer, shaders, and vendored Cargo dependency sources and notices. Dependencies keep their own licenses. NSIS is installed separately as a build tool.

Upload each binary, its matching source archive, and all `.sha256` files to the same release. Keep source available at no extra charge wherever the binaries are offered, as described in [GPL section 6(d)](https://www.gnu.org/licenses/gpl-3.0.html#section6). GitHub's automatic source snapshots do not replace these archives of exact build sources and vendored dependencies. Separating source keeps the portable download small without dropping source or notices from distribution.

Release builds optimize for size with full LTO and stripped symbols, so the last step takes several minutes on one core; use debug builds while developing. `Cargo.toml` lists the packages built for speed instead, and those built for the smallest size. Only the icons in `ui/assets.rs` are embedded, and a test names any that are missing. Checked-in bytecode avoids recompiling shaders in ordinary builds. Linux packages depend on host graphics, audio, and font libraries; they are not universal AppImages. Windows builds are unsigned. Build success does not establish renderer or audio-device compatibility.

## Configuration and privacy

`Preferences` stores volume, shuffle, repeat, theme, accent, artwork visibility, folder watching, ReplayGain, and the layout, order, and columns of each page in the local library. Defaults use a dark theme, red accent, visible artwork, enabled folder watching, and disabled ReplayGain. There is no required account, backend, or network configuration.

Set `MIXDIO_DATA_DIR` to use an isolated library for testing. `AppPaths` creates the directory and cover cache, and selects `library.sqlite3`. Music folders displays the resolved directory. Browsing and scanning read music files; only an explicit metadata Save writes them. Use fixture copies for editor tests. Reset and cleanup operations act on application records and generated artwork.

Startup diagnostics use `startup.log` in the data directory, normally `%LOCALAPPDATA%\Tremors\Mixdio\data\startup.log` on Windows, with `Mixdio-startup.log` in the system temporary directory as a fallback. Logs remain local. Desktop media controls expose current-track metadata to the operating system. See [privacy policy](PRIVACY.md) for stored data, backup, reset, removal, and website requests.

## Verification

Run focused checks appropriate to the change:

```bash
cargo test --locked -p mixdio-core
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
```

Code for the other system is not compiled by these. After changing audio output, media controls, or dependencies on Linux, also check Windows with the [cross-compilation toolchain](#windows-gnu-cross-build-from-linux):

```bash
cargo clippy --locked -p mixdio-core -p mixdio --target x86_64-pc-windows-gnu -- -D warnings
```

Core integration tests cover real decoding and seeking, embedded artwork, SQLite persistence, scanner safety, duplicate queues and restoration, lyrics, ReplayGain, relocation, and folder watching. Fixtures are original 440 Hz, 0.25-second tones with test metadata; tests need no FFmpeg or fixture downloads.

Record verification results and limitations under [Recording results](#recording-results); keep unfinished checks in [TASKS.md](TASKS.md). Builds and virtual-display tests do not establish native rendering or physical sound output. Complete the following manual checks before declaring a release ready.

### Desktop manual checklist

Use an isolated `MIXDIO_DATA_DIR` and real music on each supported desktop environment. Synthetic fixtures verify codecs, rather than listening quality.

| Area | Checks and expected behavior |
| --- | --- |
| Startup and display | Launch on Windows and Linux; check icons, fonts, resizing, scaling, and window close. Closing the window must exit the process, unless **Keep playing when closed** is on. |
| Opening files | Open one file, several at once, a folder, a CUE sheet, and an M3U playlist from the file manager, with Mixdio closed, open, minimized, and in the mini player. One process remains, and several files play in order. Tracks outside the library offer to add their folder and cannot be favorited or edited. |
| Mini player and notification area | Switch with the dock button and Ctrl + Shift + M, drag it, seek, change the volume, and close it. On Windows it stays on top and returns to its place, also after unplugging a display. With **Keep playing when closed**, close the window and use every entry of the icon's menu. |
| Folders and scanning | Add native-picked and typed folders, including invalid paths, Unicode names, nested folders, unavailable roots, and overlapping roots. Cancel midway and confirm tracks already read are kept, nothing is pruned, and the next scan continues. Unchanged files skip parsing; changed tags and sidecar lyrics refresh. Relocation retains matching favorites and playlist entries. |
| Automatic updates | Add and delete files under a registered root; verify automatic imports and pruning after a completed scan. Disable watching and verify imports stop. Unavailable roots retain tracks; removing an overlapping root preserves tracks covered by another. |
| Browsing | Browse songs, albums, artists, genres, favorites, recently added, most played, and playlists. Exercise global and view searches, including song selection below grouped results. Check every layout, sort order and direction, clickable headings, column choices, album disc/track ordering, menus on every kind of row, cover, and page, and album/artist links. Select with click, Ctrl, Shift, Ctrl + A, and arrow keys in lists and grids, filter a page, and go back and forward with buttons, keys, and mouse side buttons. |
| Playlists | Create, rename, and delete playlists. Add duplicate tracks, reorder with buttons and drag-and-drop, drop tracks and albums on a playlist in the sidebar, and remove one and several occurrences, then undo. Drop a folder, an audio file, and an M3U file on the window. Audio files must remain untouched. |
| Editing several files | On disposable music copies, change and remove tags of files that share and differ in them, set a cover, enter a wrong disc number, undo a field, and leave with unsaved changes. Untouched tags stay as they are. |
| Metadata editor | On disposable music copies, edit common/extended tags, lyrics, and pictures; save and reopen, preserving audio and curation. Check read-only files, outside changes, duplicate fields, unsupported pictures, navigation guards, and saving the loaded track on each platform. |
| Sleep timer and filters | Set/cancel timer presets, check fades and track completion with real audio, and verify duration/folder filters preserve favorites and playlist entries when restored. |
| Queue | Exercise Play next, append, shuffle toggles, reordering, removal, and clear. Current duplicate identity must remain correct. Remove the current track and the final entry while playing and paused. |
| Audio | Play, pause, resume, and seek real MP3, FLAC, PCM WAV, Ogg Vorbis, AAC/ADTS, and AAC/ALAC M4A. Listen for correct speed, pitch, and both channels. Seek while playing, paused, and after completion. Check Previous restart, Next, repeat off/all/one, end of queue, volume, mute, and ReplayGain. |
| Recovery | Try corrupt or missing files; show an error and allow another track to play. Disconnect or change audio output; report the failure and allow Play to reconnect. |
| Persistence | Quit while paused and playing. Reopen with the same queue, cursor, position, and preferences, with playback paused. Remove a saved queued song and verify safe restoration. Track preferences survive metadata rescans. |
| Lyrics | Check plain embedded lyrics, UTF-8 LRC sidecars, and millisecond ID3 SYLT. Verify highlighting, scrolling, and seeking timed lines; change tracks with lyrics and fullscreen open. |
| Appearance and input | Check light/dark/OLED themes, reduced motion, every accent, buttons/sliders, artwork visibility, fullscreen, and [all keyboard shortcuts](README.md#keyboard-shortcuts). Text-input spaces and arrows must edit text without changing playback. |
| Media controls | Exercise Windows SMTC and Linux MPRIS Play/Pause/Next/Previous/Seek/Volume and metadata, plus Shuffle and Repeat on Linux, while the app is unfocused. Check local artwork URLs containing spaces and Unicode. |
| Data safety | Remove roots, reset an isolated library with and without retained roots, and check confirmations. Music and lyrics remain on disk. Generated-artwork cleanup preserves referenced covers. |
| Performance and accessibility | Measure release startup, scanning, scrolling, memory, and CPU on a large real library. Check focus order, keyboard access, and display scaling before making performance or accessibility claims. |

### Windows installer checklist

- Run setup as a normal user. It installs under the user's local Programs directory without an administrator prompt.
- Verify desktop and Start menu shortcuts open the installed app. Windows Installed apps shows the correct name, version, and uninstaller.
- Choose and clear each component. With **Open music files**, Mixdio appears under **Open with** for audio files and the default apps stay the same. With the folder entry, **Play with Mixdio** opens a folder.
- Run setup and the uninstaller while Mixdio is open. They ask to close it first.
- Reinstall and confirm the recorded installation location is reused.
- Uninstall with the app closed. Application files, shortcuts, the **Open with** and folder entries, and the uninstall entry disappear. Music, the library database, cached artwork, and user-created files placed in the installation directory remain.
- Keep the matching corresponding-source archive alongside any redistributed installer.

### Recording results

Record the OS version, graphics and audio devices, compiler target/build profile, codecs tested, library size, commands, results, and failures. Capture startup dialog text and the local diagnostic log when investigating launch failures. Virtual displays, software rendering, synthetic tones, null sinks, cross-builds, and Wine checks do not establish physical graphics/audio or native Windows behavior. Linux Wayland and desktop portal selection require their own runtime checks.

**Recorded baseline, 2026-10-20:** All 40 core integration tests, workspace checks including test targets, Clippy with warnings denied, and Rust formatting passed. Desktop UI modularization is complete.

Physical hardware, accessibility, installer lifecycle, and large-library checks remain open in [TASKS.md](TASKS.md#release-verification). No fresh release build or installer was produced during the restructuring.

**Subsequent build, 2026-10-20:** A native Windows x64 MSVC build passed with `cargo build --locked --offline --release -p tremors-music --target x86_64-pc-windows-msvc -j 2`, with no compiler warnings. The resulting GUI executable's embedded version is `0.1.0`; PE architecture, DLL imports, and the copied distribution binary's SHA-256 were checked. This build did not include an installer or GUI/audio runtime testing.

**Desktop integration pass, 2026-12-24:** Everything below was exercised in the running app with isolated libraries. On Linux, under Xvfb with software rendering: opening files, folders, and playlists from a second copy with and without the mini player, the command line options, expanding and closing the mini player, minimizing and restoring, editing tags of several files with undo, validation, and unsaved changes, adding an outside folder to the library, Home shelves, dropping an unknown file together with an unreadable one, and starting with an existing, a new, and a damaged library. The damaged file was left unchanged. All 186 tests and Clippy for Linux and Windows pass.

The Windows build ran under Wine 11, with stand-ins in a test-only copy for system functions that Wine lacks and with direct composition turned off. Handing over files, the mini player, the notification area icon and its menu, closing to the notification area, and following a light or dark system at startup worked. The installer ran under Wine 9: its choices, the **Open with** entries, a silent update, refusing to continue while Mixdio runs, and an uninstall that keeps the library. Neither establishes native Windows behavior. Sound on Windows, the mini player staying on top, and a theme change while running were not tested.

Against 0.2.2, with release builds and 10,000 tracks on Linux, idle use is 13 and 12 ms of CPU per second instead of 15 and 13, with wake-ups unchanged within noise. Moving the pointer costs the same within noise. Memory is about 211 MB instead of 205 MB on Home, which shows more covers. With 300 different covers, minimizing now returns 19 MB of 225 MB. The Linux binary grew from 34.7 to 35.3 MB and the Windows executable from 23.4 to 23.6 MB.

**Interaction audit, 2026-12-24:** Every page and control was exercised against the running Linux app under Xvfb with software rendering, at 1200×800, with a smaller window for Songs. Checks covered pointer and keyboard selection in lists and grids, menus on tracks, collections, pages, and the sidebar, dragging to playlists and the queue, reordering, removal and undo, filtering, search, history with buttons, keys, and mouse side buttons, playlist creation, duplication, and artwork, disc headings, several artists on a track, the timer for the end of a track, playing with an empty queue, the remembered window size, and light and dark themes. Drops of a folder, an audio file, and an M3U file were simulated with an XDND client. All 167 tests and Clippy for Linux and Windows pass. Against 0.2.1, with 10,000 tracks and release builds, moving the pointer over the track list used 121 and 126 ms of the interface thread per second instead of 155 and 160 ms, and the sidebar was unchanged at 180 ms. Idle use is unchanged, memory is 205 instead of 202 MB, and the Linux binary is 34.7 instead of 34.6 MB. The Windows build was compiled but not run, so dropping files from Explorer, mouse side buttons, the system theme, and window placement there still need a manual check.

**Views, dock, fullscreen, and pointer response pass, 2026-12-23:** measured on Linux under Xvfb with software rendering, 0.2.0 against 0.2.1, both release builds. With the pointer moving over the window at about 850 moves a second and a library of 10,000 tracks, the interface thread used 227 and 266 ms of CPU per second over the track list before, and 154 and 179 ms after. Over the sidebar it used 251 and 311 ms before, and 191 and 206 ms after. Playback with the window visible fell from 255 to 225 ms per second for the whole process. Idle use and memory (200 and 203 MB) are unchanged within noise. The Linux binary grew from 34.4 to 34.6 MB. Building the interface crates at opt-level 3 was tried and dropped, since it added 13.6 MB for little gain; only `taffy` keeps it. Core and desktop tests, and Clippy for Linux and Windows, pass. The Windows build was compiled but not run, so pointer response, the accessibility limit, and appearance there still need a manual check.

**Listening, radio, and efficiency pass, 2026-12-23:** Formatting, workspace Clippy with warnings denied, all 136 tests, and the native Linux x86_64 release build passed. Clippy and a debug link for `x86_64-pc-windows-gnu` also passed, after fixing exclusive-output code that did not compile against the locked `wasapi` crate; nothing was run on Windows. Measurements used four shared virtual cores, Xvfb with software rendering, and a PulseAudio null sink, against a build from the 0.1.9 work, so treat them as relative. The stripped executable is 34.4 MB instead of 43.2 MB. With 10,000 tracks it uses 201 MB when idle instead of 225 MB. Wake-ups fell from 229 to 123 per second when idle, from 722 to 551 while playing, and from 435 to 25 when paused and minimized, where processor use fell from 1.8% to 0.1% of a core. With 50,000 tracks and 20,000 listens, a weekly report took 41 ms, song radio 40 ms, and the check-up 168 ms on the library worker. Recordings of the null sink confirmed that sound returns without gaps after the device rests, including after seeking or skipping while paused. MPRIS methods, properties, and signals were exercised with `gdbus`. GUI checks at 1200×800 and 980×640 covered play counting, turning history off and clearing it, autoplay, undo for playlists, tracks, mixes, and the queue, and creating, editing, and saving mixes. Windows, exclusive output, hardware rendering, physical audio, Wayland, and real libraries remain unverified.

**Performance pass, 2026-12-22:** Formatting, workspace Clippy with warnings denied, all 106 tests, and the native Linux x86_64 release build passed. Measurements compare 0.1.8 with 0.1.9 on four shared virtual cores under Xvfb with software rendering and a PulseAudio null sink, using synthetic libraries, so treat them as relative. With 10,000 tracks, opening Up Next used 267 MB instead of 1,607 MB, scrolling Albums leveled off near 411 MB instead of passing 1.3 GB, and 20 volume key presses took 1.8 s of processor time instead of 7.1 s. With 50,000 tracks, applying a favorite took 58 ms instead of 339 ms, sorting Songs 33 ms instead of 134 ms, and a search keystroke 57 ms instead of 142 ms. Playback used 24% of a core instead of 73%, mostly software rendering. Scanning 200 MP3 files that each embed a different 1,200 px cover took about 4 s in the app instead of about 18 s. A recording of four split FLAC files had no silent gaps, and cancelling a scan kept the tracks already read. Windows, hardware rendering, physical audio, and real libraries remain unverified.

**Desktop redesign, 2026-10-22:** The native Linux x86_64 debug build, all 43 core integration tests, Rust formatting, and workspace Clippy with all targets and warnings denied passed. GUI checks used Debian 13, Xvfb, Mesa software rendering, an ALSA null sink, and an isolated library of 24 tagged MP3 tones with embedded artwork and local LRC files. Checks covered folder import, global search, library and artist galleries, artist Albums/Songs views, album details, favorites, playlist creation/renaming and adding tracks, mosaic artwork, queue navigation, timed lyrics, fullscreen transitions, scrolling, empty libraries, and light/dark themes at 980×640, 1200×800, and 1440×960. This establishes the tested native layouts and workflows; physical audio, hardware rendering, Windows, Wayland, and portal dialogs remain separate release checks.

**Local library feature batch, 2026-10-21:** All 55 core integration tests, workspace Clippy (`--all-targets -- -D warnings`), formatting, and the native Linux debug build passed. Fixture edits round-tripped text tags and embedded lyrics in WAV, MP3, FLAC, Ogg Vorbis, AAC/ALAC M4A, and AAC/ADTS with identical decoded audio samples. Tests also covered picture insertion/removal in six containers, WebP-to-PNG conversion, preservation of comment descriptions and private frames, outside-file conflicts, playlist order/duplicates/relative paths, import/export through the library worker, custom-artwork cleanup, non-destructive filters, folder-cover cache invalidation, and timer deadlines/fades. Native Xvfb checks with the isolated 24-track library covered OLED persistence, theme controls, timer dialogs, recent listening, playlist controls, duration filtering/restoration, metadata saving, artwork descriptions, navigation guards, sticky save controls at 980×640, and fullscreen at larger sizes. Windows, physical output, real-device fade timing, Wayland, and native portal dialogs remain unverified; no release package was produced.

**Native interaction and scrolling audit, 2026-10-22:** Mouse, wheel, keyboard, and normal window-close requests were exercised against the running Linux app under Xvfb/Mesa, using an isolated synthetic library of 384 tracks, 68 albums, 38 artists, 40 genres, 37 playlists, a 120-entry queue, and 120-line plain/timed lyrics. Checks covered the ends of library lists/galleries, independent sidebar/page/shelf scrolling, Home footer access, keyboard paging, search → artist → Back restoration, queue/playlist entry actions, settings/folder sections, modal Tab/Shift-Tab/Escape, collection activation, metadata conflict feedback, and cancellation of closing an unsaved draft. Layout checks spanned 980×640, 1200×800, and 1440×960. Fixes keep horizontal gestures in shelves, restore page/query/view state, wrap and virtualize complete lyric lines, pause following on manual scrolling, and keep modal shortcuts from reaching the underlying player. All 55 integration tests, workspace Clippy, formatting, and the native debug build passed. This is a documented interaction audit, not a claim of exhaustive UX parity or accessibility compliance. Windows, Wayland, physical audio/fade timing, touch/trackpad hardware, screen-reader output, and portal file pickers remain unverified; this environment lacks a file-picker portal backend.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Windows app fails before rendering | Read the startup error and local diagnostic log. Use a release package or retain the development shader sources for a debug executable. |
| Windows compiler or resource tool is missing | Run from Visual Studio Developer PowerShell with the C++ tools and Windows SDK installed. |
| No sound or device disconnected | Check desktop audio output and the file's supported codec. Press Play to reconnect after a device error. |
| Linux folder picker is unavailable | Install the desktop portal and its backend, or enter a path directly. |
| Linux media controls are unavailable | Confirm a session D-Bus and a desktop that supports MPRIS. |
| Folder changes do not appear | Check folder availability and the watching preference; run a manual scan. |
| Website counters are unavailable | GitHub's API may be unreachable or rate limited; release and repository links work independently. |

## Third-party notices

### Windows renderer source and shaders

`mixdio-app/third-party/gpui-pre-windows/` contains GPUI Windows 0.3.7
from crates.io, copyright Zed Industries, licensed under Apache-2.0. Its original
[Apache-2.0 license](mixdio-app/third-party/gpui-pre-windows/LICENSE-APACHE) and HLSL/Rust source are included. Cargo.lock pins the remaining dependencies.

The local build script embeds checked-in DXBC shaders for release builds on either
a Windows or Linux build host. Upstream release compilation assumes a Windows
host; upstream debug rendering instead reads HLSL files from the build machine's
Cargo source directory. Debug executables therefore must stay in their development
environment and must not be distributed as portable applications. The local
jump-list code also measures its fixed UTF-16 buffer in Rust instead of calling
ICU `u_strlen`, eliminating a GNU import of `icuuc.dll` that is unavailable on
some Windows installations. The replacement is bounded by the actual buffer.
Accessibility trees are sent at most ten times a second unless the focus moves,
because raising their events waits for every listening program.

The 18 shader files were compiled from the included, unchanged HLSL sources using
Microsoft Windows SDK 10.0.26100.3916 (`fxc.exe`, compiler 10.1), with `/O3`,
vertex profile `vs_4_1` and pixel profile `ps_4_1`. SHA-256 checksums are recorded
in `shaders/SHA256SUMS`. Regenerate them on Windows with
`mixdio-app/scripts/compile-shaders.ps1`; ordinary builds use the checked-in
bytecode and do not run the shader compiler. The SDK compiler is a build tool and
is not distributed with the application. Windows and Linux application builds are native; Wine is not a runtime requirement.

Application distribution retains GPL-3.0-only. Dependency licenses and notices
remain with their sources in the corresponding-source package.

### Installer notices

The installer uses unmodified NSIS 3.11 or newer and its LZMA engine. Its third-party
copyright and license texts are in `mixdio-app/installer/licenses/NSIS.txt` (packaged as `NSIS-LICENSES.txt`), also installed with the app.
NSIS itself is open source; application licensing remains GPL-3.0-only. NSIS is
a build tool, with native compiler packages available for Windows and Linux.
NSIS source is available from [the NSIS project](https://sourceforge.net/projects/nsis/).
The packaging scripts vendor Cargo dependencies; NSIS is installed separately as a build tool.

## Website architecture and maintenance

The public website is a static site under the root `docs/` directory. It uses HTML, CSS, JavaScript, system fonts, and local artwork, with no build step or backend.

| File | Responsibility |
| --- | --- |
| `docs/index.html` | Metadata, product content, navigation, privacy, developer credits, FAQ, and download links |
| `docs/styles.css` | OLED black presentation, typography, responsive grids, focus treatment, and reduced-motion behavior |
| `docs/scripts.js` | Published GitHub release metadata, stars, forks, and asset download counts |
| `docs/assets/` | Website copies of the app branding and developer avatar |

### Local preview and checks

From the repository root:

```bash
python -m http.server 8080 --bind 127.0.0.1 --directory docs
```

Use `python3` on systems where that is the Python command. Open `http://127.0.0.1:8080/` and check desktop, phone, and tablet widths, navigation, FAQ controls, keyboard focus, images, section anchors, and Markdown links. Confirm there is no horizontal overflow and that the site remains usable without JavaScript or an available GitHub API. Stop the preview server after testing.

At 760px and below, navigation moves to a second header row and content grids stack. At 360px and below, counters use two columns. The 1000px breakpoint adjusts artwork and typography. Images scale within their containers; reduced-motion preferences disable smooth scrolling.

### Published release metadata

The script reads the public repository, latest release, and paginated releases endpoints. Stars and forks come from repository metadata. Total downloads sum assets across all release pages; latest downloads sum only the latest release's assets. Published tags are displayed as GitHub metadata. Release links let users choose a package without guessing artifact names or hardcoding application versions and statistics.

API requests have a timeout and fail independently. Missing counters remain unavailable, rather than displaying invented values; ordinary repository and download links remain usable.

### Hosting and content

In repository Settings, then Pages, select deployment from the intended branch's `/docs` folder. The project URL is `https://qtremors.github.io/tremors-music/`. Hosting configuration and source edits are separate operations.

Use relative asset links and GitHub source links through `blob/HEAD/`. Keep product copy aligned with README and current implementation. Usage lives in README; build details and recorded verification results live here. Navigation uses section anchors and links to Markdown, with one HTML landing page. Keep version-specific changes in CHANGELOG and unfinished work in TASKS.

## Maintenance

Keep public documentation focused on completed behavior, accurate platform support, and current capabilities. Keep the current release detailed and summarize earlier releases in `CHANGELOG.md`. Record completed verification and its limitations here; track unfinished implementation and release checks in `TASKS.md`.

Canonical app branding and the developer avatar live in `assets/`; refresh matching copies in `docs/assets/` together. The static website requires no Node runtime, bundler, external fonts, or backend. Its JavaScript reads public GitHub release metadata and statistics; links remain usable when that API is unavailable. Repository changes do not publish the site, create a release, or configure GitHub CI/CD.


**Extended local features and compact shell, 2026-10-22:** The player is 64 px, the toolbar is 48 px, and content/header insets align. Dedicated core modules own versioned curation archives (`backup.rs`), lyric sidecar documents (`lyrics/file.rs`), sample processing (`playback/effects.rs`), preloaded sources (`playback/source.rs`), and device commands (`playback/worker.rs`). Backups match paths rather than IDs, add new playlists, merge favorites/history, map a relocated root, optionally restore preferences, and validate artwork before a transaction. Sidecar saves reject outside changes and leave audio untouched. Gapless playback queues already-open decoders before the boundary; token/generation checks reconcile transitions with the UI, and sleep timers disable preloading. EQ uses per-channel biquads; speed changes tempo and pitch together. Common TTML clock times/spans are supported; frame/tick timing, styling, and external entities are not.

The expanded 72 core unit/integration tests pass, including sample-exact continuous joins, stale-preload replacement, active/preloaded decoder leases, EQ response/balance, path-mapped curation/artwork restore, transaction rollback, Unicode word ranges, TTML, sidecar conflicts, and worker round trips. Native interaction checks additionally exercised ordered bulk queue/playlist actions, folder navigation/paging, persisted EQ presets/speed changes, lyric draft/conflict/save workflows, and saved offsets. A paced null audio sink allowed observing the UI advance between local tracks while the core sample test established no inserted samples at a prepared boundary. This establishes neither physical listening quality nor device timing. Windows, Wayland, screen readers, scaling, physical audio/fades, and operating-system picker portals still need native validation.


**Input geometry follow-up, 2026-10-22:** Default component sizing combined a 32 px field with 8 px top/bottom padding and a roughly 20 px text line, leaving insufficient content height. `ui/inputs.rs` now provides 38 px form fields with 7 px vertical padding and a 22 px line, 32 px search with 4 px vertical padding, and padded multiline controls with explicit minimum heights. The lyric editor adapts its textarea height to the viewport. Home/End use virtualized item navigation, including short lists that fit without scrolling. All search, folder/filter, playlist/relocation, backup mapping, metadata/artwork, and lyric inputs use these builders. Native glyph and minimum-size checks are recorded with the interaction audit.
