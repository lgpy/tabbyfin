# Tabbyfin: Roadmap

What's still open. Finished work is listed in a line per area; its details are in the code, `docs/PLAN.md` and git history. What has been built but still needs checking on real hardware, servers or with a second person is in [`TESTING.md`](TESTING.md).

- **Priority:** **P1** is needed before calling it v1, **P2** is expected by most users soon after, **P3** is nice to have or a later scope.
- **Effort:** **S** is under a day, **M** a few days, **L** a week or more, or blocked on hardware we don't have.

## Where things stand

v1 scope is done: sign-in (password and Quick Connect, several accounts), Home, libraries, search and item pages, playback inside the window with server reporting, SyncPlay, remote control, Settings, and packages for Linux, Windows and macOS from CI. The whole app is in the cozy look (`docs/DESIGN.md`).

The big gaps:
- **Release:** no signed macOS or Windows build.
- **macOS:** libmpv isn't bundled and video is drawn in software.
- **Testing** on hardware we haven't touched (NVIDIA, Intel, real Linux GPUs, macOS) and a real mouse and keyboard (`TESTING.md`).

## 1. Release

Done: license (GPL-3.0-or-later), package metadata, log files in release builds, `cargo fmt` in CI, the README and its screenshots, smoke tests of the CI artifacts (the Windows zip signs in and plays; the `.deb`, tarball, AppImage and Flatpak start in Ubuntu 24.04 containers). What's left needs a real Linux desktop or a Mac, and is in `TESTING.md`.

## 2. Playback

Done: skip intro and outro (each kind asks, skips with Undo, or is left alone), the up-next card and autoplay, chapters, trickplay thumbnails, speed, subtitle and audio delay, subtitle size and position, searching the server's subtitle providers and adding the result (from the player and the item page), server-side subtitle sync with LAPSE, a second subtitle track, the seek step and default speed as settings, aspect modes, deinterlacing, frame stepping and an A-B loop, the time-left clock, mouse niceties, previous and next, the display kept awake while a video plays, picture-in-picture (a small always-on-top window on the desktop, the system's on Android), the system's media controls (media keys, Windows' overlay, MPRIS, Now Playing), the window's title and Windows' taskbar progress, the resume prompt, *Play next* and *Add to queue* in the item menu, the player's queue panel with repeat, shuffle and *Save as playlist*, *Play from here*; transcoding (H.264, and HEVC or AV1 when Settings asks for them, automatic bitrate), recovery from network drops and player crashes, volume and mute in reports, the audio output device, channel layout, passthrough, exclusive mode, volume up to 150%, remote control from other clients; SyncPlay with group UI, queue and drift correction; downloads of the original file, played from disk, and offline mode (the downloads open when the server can't be reached, and their watch state reaches it once it answers); on Android, downloads that carry on in the background under a foreground service, Wi-Fi only as a setting, the files in app-specific external storage, and Media3 playing them.

| # | Item | Pri | Effort | Notes |
|---|---|---|---|---|
| 2.1 | **Skip segments against a real plugin** | P3 | S | Segments come from `/MediaSegments`, or from chapter names without a plugin. Only the chapter fallback is tested; the dev servers have no segment plugin. Settings → Integrations → Intro Skipper reports whether a server has the plugin installed and active, but no segment has been skipped from one. |
| 2.3 | **macOS libmpv bundling** | P1 | M | macOS users must `brew install mpv` today. Bundle `libmpv.dylib` and its dependencies, fix install names with `install_name_tool`, and sign them. Needs a Mac. |
| 2.4 | **macOS GPU video** | P2 | L | macOS draws video in software, which costs a lot of CPU at 1080p and won't hold 4K. Plan: a CGL context, an IOSurface-backed `CVPixelBuffer` ring, and a Metal import beside `widgets/video/{vulkan,dx12}.rs` (whether wgpu-hal exposes what that needs is untested). VideoToolbox zero-copy should follow. Blocked on Mac access. |
| 2.5 | **Linux zero-copy decoding (VA-API)** | P2 | M | Linux GPU paths use `hwdec=auto-safe`, which ends up as `vaapi-copy`. Pass a DRM render node with `MPV_RENDER_PARAM_DRM_DISPLAY_V2` so mpv maps VA surfaces into our EGL context through dma-buf. NVIDIA should already be zero-copy through `nvdec` (untested). |
| 2.6 | **Test on NVIDIA and Intel (Windows)** | P1 | S | Only an AMD RX 6600 has been tested. ANGLE, `WGL_NV_DX_interop2` and NT-handle shared textures opened by D3D12 have per-vendor quirks. Also a hybrid laptop: the player and the UI must land on the same adapter (the app passes the UI's adapter LUID to the player). |
| 2.7 | **Test on real Linux GPUs** | P1 | M | Only Mesa llvmpipe/lavapipe (WSL) has been tested. Test AMD and Intel (radeonsi/iris, RADV/ANV) and NVIDIA's proprietary driver, on X11 and Wayland. Linear-tiled export is the likely problem area. |
| 2.8 | **HDR** | P3 | L | Frames are 8-bit RGBA, so mpv tone-maps HDR to SDR. Real HDR needs a 10-bit/FP16 shared texture and an HDR swapchain. |
| 2.9 | **Frame pacing** | P3 | M | Sync between mpv's device and wgpu's relies on `glFinish` and a 3-texture ring, without keyed mutexes or fences, and the app redraws on mpv's frame timer rather than vsync. Fine at 24–60 fps; check judder at high refresh rates. |
| 2.10 | **SyncPlay with real members** | P2 | M | Two real app instances verified against 12.3 (Windows desktop and the Android emulator, same machine): the joiner followed the group's queue, and pause, unpause and seeks from one reached the other within ~20 ms; drift correction pulled an 800 ms start skew to ~50 ms at up to 1.05× speed and held ~±50 ms. Still to do: two instances on different machines (a phone needs a portproxy to reach the dev server), the Jellyfin web client as a member, and tuning the drift thresholds (`syncplay.rs`) on real hardware. |
| 2.11 | **Chromecast** | P3 | L | Cast to Jellyfin's own receiver app from the desktop and Android, through a CASTV2 sender of our own. Built (`crates/cast`, the casting service with its redirects and handover, the cast panel, the casting controller and the now-casting bar, reconnect with backoff, the reconnect offer at launch and following another sender, and on Android the Wi-Fi multicast lock, the volume keys and the cast in the background), tested against a fake device, tried on a Chromecast and started on the Android emulator. Left: the rest of the checks on a Chromecast and a Google TV, and a phone casting to one. Plan in [`chromecast.md`](chromecast.md). |

## 3. Browsing and library

Done: keyboard navigation everywhere, library sort and filters, favorites, cast and crew, collections and playlists (with editing), blurhash placeholders, item page extras (trailers, extras, more like this), Home's own layout (hero, Continue Watching with Next Up, Latest Movies and Latest TV Shows side by side, fitting the window) with its settings on the device, the alphabet jump, context menus, playing a series or season, loading an item's page ahead of the click, Remove from Continue Watching with an undo, the desktop's Spotlight layout (Spotlight is the desktop layout: a floating bar that slides away as the page scrolls, its tabs the user's libraries, Home's hero and a Favorites tab, an item's page with its hero, facts panel, round-faced cast and Spotlight's playlist entries, a show's page with its season line and episode grid, a person's page with their portrait and biography, a library's pills over a poster grid that fills the window, Favorites' shelf per kind with *See all*, Search's own field with recent searches and a pill per kind, Downloads' rows with *Pause*, and Settings' brand wash, menu with summaries, rows on the backdrop and the preview of the row under the pointer; a phone in portrait has Spotlight's frame and every page in its own layout, with full-width item shelves and wrapping Settings labels).

| # | Item | Pri | Effort | Notes |
|---|---|---|---|---|
| 3.1 | **Playlist sharing and reordering** | P3 | S | Playlists are shared with everyone or no one; sharing with chosen users needs admin rights to list them. Entries move with buttons and keys, not by dragging. |
| 3.2 | **Remote trailers** | P3 | S | Untested: the dev server won't take `RemoteTrailers` through an item update, so the dev data has none. |
| 3.3 | **Other media types** | P3 | L | Music, Live TV, books and photos are out of v1 scope. Music would be first, since mpv already plays audio. |

## 4. Accounts and settings

Done: spoiler protection (a setting), servers found on the network at sign-in, authorising another device's Quick Connect code from the account menu, player preferences, known languages seeded from the OS, audio and subtitle defaults for movies, series and anime, subtitle appearance, theme, window size and position, several servers and users, Settings for this device and the server (languages, Home), 10.11 support (the API smoke test, and the app clicked through on 10.11.11).

## 5. Platform and packaging

Done: an Inno Setup installer for Windows, an AppImage and a Flatpak bundle beside the `.deb` and `.tar.gz`, the update notice, mirrored pinned downloads, the website (`site/`, on GitHub Pages).

| # | Item | Pri | Effort | Notes |
|---|---|---|---|---|
| 5.1 | **macOS signing and notarisation** | P2 | M | Builds are ad-hoc signed, so Gatekeeper warns on first launch. Needs an Apple Developer account. |
| 5.2 | **Windows code signing** | P2 | M | Avoids SmartScreen warnings on the installer and the exe. |
| 5.3 | **Flathub** | P2 | M | The Flatpak builds and plays from a local bundle; it isn't published. |
| 5.4 | **ARM builds** | P3 | M | Windows on ARM and Linux aarch64 aren't built. The libmpv and ANGLE pins are x86_64 only. |
| 5.5 | **Android (phones and tablets)** | P3 | L | Signs in, browses and plays by touch, in a phone layout (a bottom bar, compact pages, 48-point targets, long-press menus); Media3 (default) and libmpv (a setting) play on a phone, with a touch player page. Left: refining the touch UI, the release key in CI's secrets (CI signs the APKs on tags), predictive Back's animation and a `MediaSession`. Plan in [`android.md`](android.md). |
| 5.6 | **Tarball and AppImage dependencies** | P3 | S | Without `libxkbcommon-x11` (a bare container) both panic at start-up in `xkbcommon-dl` instead of saying what's missing, and the tarball doesn't list what it needs. Real desktops have it. |

## 6. Quality and engineering

Done: an integration job in CI against 12.2 and 10.11, error messages for the common failures, bounded image memory and a loading queue, the interface in English, European Portuguese and Spanish (Fluent, following the system language or the one Settings picks), an expired token ending the session from the launch, a page load and the session websocket (whose upgrade Jellyfin refuses with 403 where REST answers 401, both now read as the expiry).

| # | Item | Pri | Effort | Notes |
|---|---|---|---|---|
| 6.1 | **UI tests** | P2 | M | API fixtures, a mocked server and `egui_kittest` UI tests (`crates/app/src/ui_tests/`) cover the client, reporting, the browse cursor, sign-in, dialogs, Settings, Home, the library, the item page, the widgets, the top bar's keyboard, and the player's keys and pointer: its chapter, settings, queue and version menus, the seek and volume bars, and the fullscreen command. The video surface's own clicks (pause, double-click fullscreen, the wheel) have no frame headless and stay in `docs/TESTING.md`. |
| 6.2 | **Screen readers** | P3 | L | Keyboard reach, contrast (WCAG AA) and text size are done, and every widget names itself to AccessKit, but no screen reader has been tried. |
| 6.4 | **Performance on real hardware** | P3 | M | Profiled only in WSL debug builds (10,000-item fake library: about 640 MB, posters in view 0.5 s after a fast scroll). Check a release build on real hardware. |
| 6.6 | **Keep mpv's token to the server** | P3 | M | mpv sends the `Authorization` header with every request for a file, so a server's HLS playlist or redirect can point it at another host, which then receives the token (the server's own, so the gain is small). ffmpeg has no per-host rule: the fix is a loopback proxy in the app that adds the header for the server's origin only and refuses the rest. |

## Suggested order

1. **Hardware testing (2.6, 2.7):** borrow or rent an NVIDIA/Intel machine; ask testers with Linux desktops.
2. **Signing and Flathub (5.1–5.3).**
3. **macOS (2.3, 2.4, 5.1)** once a Mac is available.
4. **Android (5.5)**, following the milestones in `android.md`.
