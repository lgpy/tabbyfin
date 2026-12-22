# Dev Jellyfin server

A local Jellyfin 12.2 with a small synthetic library, for developing against, plus an optional 10.11 server for the minimum supported version.

```sh
mise run dev:setup     # generate media, start the server, run the startup wizard, scan
mise run dev:down      # stop it
mise run dev:reset     # wipe the server state (keeps the media) and set it up again
```

Without mise, the same steps by hand:

```sh
bash dev/make-media.sh                       # generate test media into dev/.data/media (needs ffmpeg)
docker compose -f dev/compose.yaml up -d     # start the server on http://localhost:8096
python dev/setup-server.py                   # run the startup wizard, create libraries, scan
```

These are bash scripts: run them from Git Bash on Windows (the mise tasks do that for you), and use `python` rather than `python3`, which on Windows is a Microsoft Store stub. Docker Desktop has to be running for the server.

Login: `dev` / `dev` (an administrator), and `dev2` / `dev2` for testing several users. Legacy authorization is disabled, which is the 12.x default.

**Library contents**
- `Test Movie (2024)`: three versions (1080p and 720p H.264, and 4K HEVC 10-bit for hardware decoding), a local trailer and a featurette (20 s each, without chapters). Science Fiction and Documentary, tags `test pattern` and `multi-version`, rated PG.
- `Second Movie (2025)`: has an external `.en.srt` subtitle. Comedy, tag `test pattern`, rated PG-13.
- The setup script sets the movies' genres, studio, tags and ratings (locked, re-applied when they differ), for the item page, "More like this" and the library filters.
- `Test Show`: Season 1 with three episodes, Season 2 with two.

Every video is 60 s long and has:
- English and Japanese audio tracks.
- An embedded English subtitle track.
- Chapters: Intro (0–10 s), Episode, and Credits (the last 15 s), for skip intro and the up-next card. `make-media.sh` adds them to videos made before it did; rescan the library afterwards.
- Trickplay tiles (a 320 px thumbnail every 10 s) for the seek-bar preview, and chapter images. The setup script turns both on and starts the server's tasks without waiting; they appear a minute or two later.

Remote metadata and image fetchers are turned off, so the fake titles never match real TMDb or TVDb entries.

**Minimum version (10.11):** `mise run dev:min` starts Jellyfin 10.11 on http://localhost:8097, with its own state in `dev/.data/min` and the same media, sets it up the same way (also turning legacy authorization off, which 10.11 leaves on), and runs `cargo run -p jellyfin --example smoke` against it. `mise run dev:down` stops both servers.

**Websocket check:** `cargo run -p jellyfin --example socket` (with `JELLYFIN_URL=localhost:8097` for 10.11) connects the session websocket, samples the server clock and waits for a `UserDataChanged` push after toggling a movie's watched state (which it toggles back). `JELLYFIN_SOCKET_HOLD=150` also checks that the keep-alive holds the connection.

**Network drops:** debug builds take extra mpv options from `TABBYFIN_MPV_OPTIONS` (`name=value;…`). With a small cache, `"ao=null;cache=no;demuxer-max-bytes=4MiB;demuxer-readahead-secs=0.5"`, playback actually depends on the network, so `docker stop` / `docker start` of the server during playback exercises the reconnect. Play an item with no resume point (mark it unwatched first), or it may finish before the outage matters.

**Test fixtures:** `python dev/capture-fixtures.py http://localhost:8096 12.2` and `python dev/capture-fixtures.py http://localhost:8097 10.11` save real responses (items, playback info, segments…) to `crates/jellyfin/tests/fixtures/<version>/`, with tokens and API keys zeroed. `cargo test -p jellyfin` parses them all into the client's models. Recapture after changing the dev media or adding a model.

**Player process:** playback runs in `tabbyfin --player-host` (see `docs/PLAN.md` §5.1b). `TABBYFIN_PLAYER=embedded` runs libmpv in the app instead, to compare. To test crash recovery, kill the host process during playback: on Windows, `Get-CimInstance Win32_Process -Filter "Name='tabbyfin.exe'" | Where-Object CommandLine -like '*--player-host*'` lists them, and `Stop-Process -Id <pid> -Force` kills one (don't kill the app's own process). On Linux, match it by process name (`pgrep -x tabbyfin`, then check `/proc/<pid>/cmdline` for `--player-host`), since `pkill -f -- --player-host` also matches the shell running it.

**SyncPlay:** `cargo run -p jellyfin --example syncplay` is a scripted group member. It joins (or creates) `SYNCPLAY_GROUP` (default `dev group`), plays along with `Buffering`/`Ready`, prints every update and command, and runs `SYNCPLAY_SCRIPT`, e.g. `"wait:12 queue:<item id> wait:6 pause wait:3 unpause wait:5 seek:30 wait:5 stop leave"`. Debug builds of the app join a group at startup with `TABBYFIN_SYNCPLAY=<group name>` (once the session websocket is connected), so the app and the example can be run together; with `TABBYFIN_ROUTE=play:<id>` too, the item plays for the group once it's joined. `TABBYFIN_SYNCPLAY_SKEW_MS=800` makes the app start playback that late, to watch drift correction catch up (`RUST_LOG=tabbyfin::syncplay=debug` logs the drift every second). If the drift keeps growing even at 0.95× speed, compare the clocks first: a WSL VM whose `CLOCK_MONOTONIC` runs slow makes mpv look fast (*WSL's clocks* below).

**WSL's clocks (only when testing under WSL):** in one WSL VM (measured 2026-10-26), `CLOCK_MONOTONIC` (Rust's `Instant`) ran about 8% slow against the server's clock and `CLOCK_MONOTONIC_RAW` (over 30 s: server 32.66 s, monotonic 30.06 s, raw 32.78 s), and `CLOCK_REALTIME` was stepped forward ~2.6 s about every 30 s to catch up. mpv keeps true time, so against the app's timeline it plays ~8% fast, beyond drift correction's ±5%: drift grows ~40 ms/s at 0.95× until it seeks. `mpv --ao=null` (and `--no-audio`) ran 1.083× against Python's `time.monotonic()` there; `--ao-null-speed=0.923` slows it to the guest's clock for tests. The server runs in the same VM, so its `When` and the app's wall clock step together and `ServerClock` stays exact. Timing measurements need care until the VM is restarted (`wsl --shutdown`).

**Reset everything:** `docker compose -f dev/compose.yaml down && rm -rf dev/.data/config dev/.data/cache` (in Git Bash; in PowerShell it's `Remove-Item -Recurse -Force dev/.data/config, dev/.data/cache`), then run the start and setup steps again. Docker Desktop maps the bind mounts to your user, so no `sudo` is needed.

**Keys without a keyboard:** debug builds take `TABBYFIN_KEYS="down right enter wait escape"`: the first key 3 s after launch, 250 ms apart, on any screen (sign-in included). Keys are named as on a keyboard (`down`, `shift-tab`, `ctrl-f`, `alt-left`, `pageup`, `]`, `a`), `wait` pauses for a second, and `down*40` presses a key 40 times, 30 ms apart. Printable keys type their text into a focused field. `debug::KeyScript` injects each press into egui's input in `App::raw_input_hook`, so it takes the same path as a real key; a press is only injected into a pass that will draw, so a script waits while the window is covered and then plays out in order, one press per pass.

**Big library:** `python dev/fake-library.py` is a proxy in front of the dev server that adds a 10,000-movie library with generated posters (see its header). With a copy of the config signed in to the proxy and `TABBYFIN_KEYS="wait wait wait down*150 wait"`, it shows how many posters a fast scroll loads, how many at once, and how long the last ones take; sample the app's CPU and memory with Task Manager (Details → `tabbyfin.exe`) or `Get-Process tabbyfin | Select-Object CPU, WorkingSet64` (`/proc/<pid>/stat` and `VmRSS` on Linux). `TABBYFIN_ROUTE=library:ffffffffffffffffffffffffffffffff:movies` opens its grid as a normal library page. With `TABBYFIN_CONFIG_DIR` set, the image cache goes under it too (`<dir>/cache`), so these runs don't fill the real one.

**Update notice:** debug builds check `TABBYFIN_UPDATE_URL` instead of GitHub's latest release, on every launch rather than once a day. Serve a JSON like `{"tag_name": "v9.9.9", "html_url": "https://…"}` (e.g. `python -m http.server`) to see the notification.

**Component gallery:** `mise run gallery` (or `cargo run -p gallery`) builds and launches the standalone Tabbyfin component gallery: a normal eframe window with every `crates/app/src/widgets/` module, live examples, sample state and local theme/text-size/animation controls. It needs no server or sign-in, uses a temporary config directory of its own, and is never part of the main `tabbyfin` binary (the app's `gallery` feature is off by default and only the separate `crates/gallery` executable enables it). The headless `crates/app/src/ui_tests/gallery.rs` below stays the snapshot mockup catalogue for the `ui-mockup` skill.

**Mockups** (`ui-mockup` skill, `--features mockup`): `TABBYFIN_MOCKUP_SRC` is the Rust file `ui_tests/mod.rs` includes as its `scratch` module (`crates/app/build.rs` points it at an empty stub when unset, so the feature always builds). `TABBYFIN_MOCKUP_DIR` is where the renders and their `.json` sidecars are written (default `target/mockups`). `TABBYFIN_MOCKUP_PREVIEW` names a list of mockups for `ui_tests::mockups::preview` to draw as one image; without it that test does nothing.

**Website:** `site/` is the project's page, published to GitHub Pages by `.github/workflows/pages.yml` on every push to `main` that touches it. It's plain HTML, CSS and JavaScript with no build step, served at https://tabbyfin.lgpy.dev/ (the domain is set in the repository's Pages settings), and every URL it loads is relative. `mise run site` serves it on http://localhost:8137. Its Content-Security-Policy allows no inline scripts or styles and one outside request, GitHub's API for the latest release, which fills in the download links; without it they lead to the releases page. Its screenshots are made from `docs/screenshots/`, with light-theme versions in `docs/screenshots/light/` that the page shows in its light theme. `mise run site:shots` (Windows) retakes them all from the debug build when the look of a page changes: it starts a Jellyfin of its own on :8098 with Blender's open movies and the open-licensed show Pioneer One, so the library has both kinds (kept in `dev/.data/shots`, the first run downloads Big Buck Bunny and asks TMDb for the artwork), opens the app once per picture with a config of its own, at the top-left of the main display, and asks the window for its picture, so nothing has to be in front (`dev/site-shots.sh` has the details, and takes the names of the shots to retake, as `mise run site:shots -- dark-home`). The phone in the hero shows the Android app's own screens (`docs/screenshots/phone/`), which `bash dev/site-phone-shots.sh` retakes from the emulator with the same library; the script's header says what has to be running. `site:shots` ends with `mise run site:assets`, which makes the website's WebP copies (and the icons, from `packaging/`) and is what to run after replacing a screenshot by hand, and with the social card, `site/assets/og.jpg`: a 1200 × 630 picture of `dev/site-og.html`, which shows the Home screenshot, taken with a headless Chromium. With a release, bump the page's fallback version (the `data-version` spans in `site/index.html`), which is what shows when GitHub's API can't be reached.
