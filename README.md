<p align="center"><img src="packaging/tabbyfin.png" alt="" width="160"></p>

<h1 align="center">Tabbyfin</h1>

A native client for [Jellyfin](https://jellyfin.org), built with [egui](https://github.com/emilk/egui) through [eframe](https://github.com/emilk/egui/tree/main/crates/eframe) and drawn with [wgpu](https://wgpu.rs). Video plays inside the app with [mpv](https://mpv.io) (libmpv); on Linux and Windows the app draws its frames straight from the GPU, without copying them through the CPU.

Runs on **Linux**, **Windows** and **macOS**, and on **Android** phones and tablets (see [`docs/android.md`](docs/android.md)). Needs Jellyfin **10.11 or newer**; developed against 12.x.

> Early days: version 0.3. See [`docs/ROADMAP.md`](docs/ROADMAP.md) for what's missing.

**Website:** [tabbyfin.lgpy.dev](https://tabbyfin.lgpy.dev/)

## Screenshots

![Home: a film to pick up again, Continue Watching, the Latest shelves, and your libraries in the bar along the top](docs/screenshots/home.jpg)

| | |
|---|---|
| ![A library grid, with its filters and sort](docs/screenshots/library.jpg) | ![A movie's page: its artwork, actions and chapters](docs/screenshots/item.jpg) |
| ![The player paused, its controls over the video](docs/screenshots/player.jpg) | ![Settings, for this device and for the server](docs/screenshots/settings.jpg) |

Films: Blender Studio's [open movies](https://studio.blender.org/films/) (CC BY), with posters and metadata from TMDb.

## Features

- **Sign in** with a username and password, or with Quick Connect. The session is kept between launches, and the token is stored in the system keychain.
- **Several servers and users**: accounts stay signed in side by side; switch from the menu under your name, or pick one on the sign-in screen.
- **Browse:**
  - Home: Continue Watching, Next Up, Latest.
  - Library grids, and movie, series, season and episode pages.
  - Sort and filter libraries (remembered per library), and browse by cast and crew.
  - Collections and playlists, with Play all and Shuffle.
  - Search.
  - Mark items as watched or as favorites; favorites get their own shelf on Home.
- **Play inside the window:**
  - Direct play of nearly anything mpv can decode. Above a bitrate you set, or when your server requires it, the server transcodes instead.
  - Hardware decoding. On Windows, frames go from the decoder to the screen without a copy.
  - Audio, subtitle and version pickers, including external subtitles from Jellyfin and optional server-side sync with the LAPSE plugin.
  - Volume, chapters (marked on the seek bar), next episode, and an up-next card that plays the next episode at the end (or not: it's a setting).
  - Playback speed, subtitle and audio delay and subtitle size from the player's settings menu; the time under the mouse on the seek bar, and a clock that can show the time left.
  - Skip intro, recap and similar, from the server's media segments (with a segment plugin such as Intro Skipper) or from chapter names like "Intro", "Opening" or "OP".
  - Resume points and watched state stay in sync with the server, including changes made on other devices.
- **Remote control** from the Jellyfin web dashboard or a phone app: play items here, pause, seek, skip to the next item, change the volume and tracks, or send a message.
- **Watch together** with Jellyfin's SyncPlay: create or join a group from the top bar, and play, pause and seek in sync with the other members.
- **Downloads and offline mode:** download an item, a season or a series from its menu or page and play it without the server; resume points and watched state are sent when you're back online. If the server can't be reached at launch, the app opens on your downloads and signs in again by itself once it can.
- **Casting** to a Chromecast or Google TV running Jellyfin's receiver app: the TV plays and reports to the server, and the app is its remote.
- **Android:** the same app with a touch layout (bottom bar, bottom sheets, a player with gestures), Media3 or mpv for playback, and downloads that carry on in the background.
- **Languages:** the interface is in English, European Portuguese and Spanish, following the system's language unless Settings picks one.
- **Isolation:** your own mpv configuration, scripts and key bindings are never loaded, so they can't change how the embedded player looks.

**Keys:** in the browsing pages, the arrow keys move a highlight over the cards, Tab and Shift+Tab jump between rows, and Enter opens. Esc or Backspace goes back, and Ctrl+F (⌘F on macOS) searches. In a library sorted by name, typing a letter jumps to it (or use the letter bar). In search, Enter in the box jumps to the results.

**Player keys:**

| Key | Action |
|---|---|
| Space | Play/pause |
| ← / → | Seek 10 s |
| ↑ / ↓ | Volume |
| M | Mute |
| Shift+N / Shift+P | Next / previous episode (or movie of the collection) |
| PgUp / PgDn | Previous / next chapter |
| Enter or S | Skip the intro, play the next episode from the up-next card, or start over after an automatic resume |
| [ / ] | Slower / faster |
| Z / X | Subtitle delay −0.1 s / +0.1 s |
| F | Fullscreen |
| Esc | Leave fullscreen, then dismiss the up-next card, then leave the player |

## Install

Download the package for your system from the [releases](https://github.com/lgpy/tabbyfin/releases).

| System | Package | Notes |
|---|---|---|
| Windows 10/11 (x86_64) | `tabbyfin-<version>-windows-x86_64-setup.exe` | Installs for your user (no admin rights needed), with a Start-menu entry and an uninstaller in Settings → Apps. libmpv and ANGLE are included. The build isn't code-signed, so SmartScreen may ask before it runs. |
| Windows, portable | `tabbyfin-<version>-windows-x86_64.zip` | The same files: unzip anywhere and run `tabbyfin.exe`. |
| Debian, Ubuntu (x86_64) | `tabbyfin_<version>-1_amd64.deb` | `sudo apt install ./tabbyfin_<version>-1_amd64.deb` pulls in `libmpv2`, Vulkan and the windowing libraries. |
| Other Linux (x86_64) | `tabbyfin-<version>-linux-x86_64.AppImage` | `chmod +x` it and run it. libmpv is included; needs a Vulkan driver, the desktop's usual windowing libraries (xkbcommon, Wayland or X11) and a 2022 or newer distribution (glibc 2.35: Ubuntu 22.04, Debian 12, Fedora 36, Linux Mint 21…). Without FUSE, run it with `--appimage-extract-and-run`. |
| Linux, Flatpak (x86_64) | `tabbyfin-<version>.flatpak` | `flatpak install --user tabbyfin-<version>.flatpak` (it fetches the freedesktop runtime from Flathub), then start it from the menu or with `flatpak run io.github.lgpy.tabbyfin`. mpv is included. Settings live in `~/.var/app/io.github.lgpy.tabbyfin/`, apart from the other packages'. |
| Linux, tarball | `tabbyfin-<version>-linux-x86_64.tar.gz` | Needs libmpv (`libmpv.so.2`), a Vulkan driver and the desktop's usual windowing libraries (xkbcommon, Wayland or X11) installed. For a menu entry, copy `tabbyfin` to `~/.local/bin/`, `tabbyfin.desktop` to `~/.local/share/applications/` and `tabbyfin.png` to `~/.local/share/icons/hicolor/512x512/apps/`. |
| macOS 12+ (Apple silicon, Intel) | `tabbyfin-<version>-macos-<arch>.zip` | Needs `brew install mpv` for playback. The app is ad-hoc signed, not notarised: right-click it and choose Open the first time. |

**Logs** are written to a daily file. *Settings → Storage → Logs → Open folder* opens it; attach the log to bug reports.

## Build from source

The easiest way is [mise](https://mise.jdx.dev), which installs the pinned Rust toolchain and tools:

```sh
mise install
mise run run      # debug build of the app
mise run ci       # what CI checks: formatting, clippy, tests
mise tasks        # everything else
```

Plain `cargo run` works too, with the Rust version pinned in `mise.toml` (1.99).

**System libraries:**
- **Linux:** a C toolchain and `pkg-config`; the Vulkan, Wayland/X11 and xkbcommon libraries and libmpv are loaded at runtime, so building needs no `-dev` packages for them. The full `apt` line is in [`docs/PLAN.md`](docs/PLAN.md) §7. Install `libmpv2` to play video.
- **Windows:** the MSVC toolchain, and Git for Windows for the bash scripts behind `mise` (mise runs its tasks through cmd.exe). For playback, `mise run run` first puts `libmpv-2.dll` and ANGLE next to the exe (`mise run dev:assets` does it on its own too, for a plain `cargo run`).
- **macOS:** Xcode command line tools, and `brew install mpv`.

**Test server:** `mise run dev:setup` starts a local Jellyfin 12.2 in Docker with a small generated library (login `dev` / `dev`). `mise run dev:min` starts Jellyfin 10.11, the minimum supported version, on port 8097 and runs the API smoke test against it. See [`dev/README.md`](dev/README.md).

## Documentation

- [`docs/PLAN.md`](docs/PLAN.md): architecture, Jellyfin API notes, and the dev environment.
- [`docs/DESIGN.md`](docs/DESIGN.md): the look: palette, type, components and how screens are laid out.
- [`docs/in-app-video.md`](docs/in-app-video.md): how video gets from mpv into the window on each OS.
- [`docs/ROADMAP.md`](docs/ROADMAP.md): missing features and open work.
- [`docs/TESTING.md`](docs/TESTING.md): what still needs testing on real hardware, servers and with other people.

## License

Tabbyfin is licensed under the [GNU General Public License v3.0 or later](LICENSE).

Packages include third-party software under its own licenses: libmpv (GPL-2.0-or-later), the egui stack (MIT OR Apache-2.0) with the fonts and icons it embeds, and, on Windows, ANGLE and the MinGW runtime. See [`packaging/THIRD_PARTY.md`](packaging/THIRD_PARTY.md).
