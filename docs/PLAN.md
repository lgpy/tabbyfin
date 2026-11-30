# Tabbyfin: Architecture

A native, cross-platform desktop Jellyfin client: the UI is built with [egui](https://github.com/emilk/egui) through [eframe](https://github.com/emilk/egui/tree/main/crates/eframe) and drawn with wgpu, and playback runs in mpv.

**Targets:** Linux, Windows, and macOS.
**Server:** developed and tested against Jellyfin **12.x** (12.2 at the time of writing). The minimum supported version is **10.11** (see §4.4).

---

## 1. Goals for v1

**In scope**
- Sign in to a server with a username and password, or with Quick Connect. The session is kept between launches. Several accounts (servers or users) can be saved and switched between.
- Browse libraries:
  - Home: Continue Watching, Next Up, and Latest.
  - Library grids.
  - Detail pages for movies, series, seasons, and episodes.
- Play with mpv. Direct play is the default because mpv decodes nearly everything. Server transcoding is only a fallback.
- Report playback to the server (start, progress, stop) so watched state and resume points stay in sync.
- Choose audio and subtitle tracks, including external subtitles from Jellyfin. Pick between versions when an item has more than one (12.0 added multiple versions for episodes).
- Navigate mostly by keyboard.

**Not in v1 (later)**
- Music, Live TV, books, and photos.
- Multiple servers at once, and admin features.
- Remote-controlling other sessions (other clients can control this one).

SyncPlay (§5.4) and casting to a Chromecast (§5.5) are part of the app, as are downloads and offline mode (§5.6).

---

## 2. Tech stack

| Concern | Choice | Notes |
|---|---|---|
| UI | **egui / eframe 0.37** | Current release. Its text shaping (harfrust/skrifa) and on-demand system font fallback (`egui_system_font_provider`, on by default) cover CJK and other scripts without bundling fonts. |
| Renderer | **wgpu** (eframe's default), wgpu 30 | One native API per OS (DX12, Vulkan, Metal), so mpv's frames can be shown without a copy everywhere: egui-wgpu takes outside textures (`Renderer::register_native_texture`). |
| Backends | DX12 on Windows (forced, or wgpu might pick Vulkan), Vulkan on Linux with GL as fallback, Metal on macOS | Windows imports D3D11 textures into D3D12, Linux imports Vulkan memory. On wgpu's GL fallback only the software video path works. |
| Widgets | egui's own | Drawn in the cozy look by our own widgets (`widgets/`, `docs/DESIGN.md`). Icons are `egui_material_icons` 0.9 (built for one egui version), with both its filled and outline fonts. |
| HTTP | `reqwest` (rustls) + `serde`/`serde_json` | Runs on our own tokio runtime on a background thread; egui never awaits (§6). |
| Player | **libmpv, embedded**, loaded at runtime | Video renders inside the egui window (§5, `docs/in-app-video.md`). |
| Persistence | `directories` + TOML config. `keyring` (v4) holds the access token. | `keyring` uses the OS keychain on all three platforms. Where no credential store exists (WSL, or Linux without a Secret Service daemon), the token goes in a file only the user can read (`<config>/tokens/`, 0600), and a warning is logged. The config is saved to a temporary file and renamed into place, so a crash mid-save can't truncate it; one that doesn't parse is kept as `config.toml.unreadable` before the defaults replace it. |
| Image cache | On-disk cache in the platform cache dir, keyed by `(item id, image type, tag, width)`; in memory, up to 256 MB of decoded RGBA images held as egui textures, least recently used dropped first | Jellyfin's `ImageTags` act as cache busters. The app decodes images itself, off the UI thread: egui's texture loaders have no budget, no queue that drops what scrolled past, and no blurhash placeholders. |
| Toasts | Our own small module | `egui-notify` is still on egui 0.36. |
| UI tests | `egui_kittest` 0.37 (a dev dependency) | Drives the pages headless through AccessKit, without a GPU when no snapshots are taken. |
| Errors / logs | `thiserror` in the library crates, `anyhow` in the app, plus `tracing` | |

**Pinning:** eframe, egui and egui-wgpu are released together and pinned in the workspace; bump them together, along with `egui_material_icons`. wgpu comes in through eframe, but the app calls its types directly (video import, textures), so its version is named in `Cargo.toml` too.

---

## 3. Workspace layout

```
tabbyfin/
├── Cargo.toml                # workspace; pins the UI stack
├── crates/
│   ├── jellyfin/             # Pure API client: no UI, no mpv
│   │   ├── client.rs         #   base URL, auth header, request helpers, error mapping
│   │   ├── auth.rs           #   AuthenticateByName, Quick Connect, logout
│   │   ├── items.rs          #   views, items, resume, next up, latest, seasons/episodes
│   │   ├── playback.rs       #   PlaybackInfo, stream/subtitle URLs, session reporting
│   │   ├── images.rs         #   image URL builder
│   │   ├── ticks.rs          #   Ticks newtype (1 tick = 100 ns) <-> Duration
│   │   ├── models.rs         #   hand-written DTOs, only the fields we use
│   │   ├── error.rs          #   Error, the one error type of the crate
│   │   ├── system.rs         #   probing the server, ServerVersion and the minimum supported one
│   │   ├── download.rs       #   an item's original file: URL, range requests, the body stream
│   │   ├── socket.rs         #   the session websocket: keep-alive, reconnect, typed pushes
│   │   ├── remote.rs         #   remote-control messages and the session's capabilities
│   │   ├── syncplay.rs       #   SyncPlay requests, group updates and commands
│   │   └── time.rs           #   ServerClock (/GetUtcTime), UTC timestamp parsing and formatting
│   ├── cast/                 # CASTV2 (Chromecast) sender and the Jellyfin receiver's contract: no UI (§5.5)
│   │   ├── codec.rs          #   CastMessage protobuf by hand, length-prefixed frames
│   │   ├── channel.rs        #   TLS to the device, heartbeat, requestId matching
│   │   ├── receiver.rs       #   GET_STATUS, LAUNCH, STOP, SET_VOLUME
│   │   ├── discovery.rs      #   mDNS browsing (mdns-sd)
│   │   ├── jellyfin.rs       #   Envelope, Command, PlayRequest, ReceiverEvent, MediaStatus
│   │   └── fake.rs           #   a scripted device on loopback (feature `fake-device`, for tests)
│   ├── player/               # mpv via libmpv: no UI
│   │   ├── lib.rs            #   Player: load, set_property, command, add_subtitle, quit
│   │   ├── events.rs         #   PlayerEvent enum and event translation
│   │   ├── host.rs           #   the player host process (`tabbyfin --player-host`): libmpv and its video output
│   │   ├── remote.rs         #   the app's side of the host: spawns it, relays commands, events and frames
│   │   ├── wire.rs           #   the messages between the two, over the host's stdin and stdout
│   │   ├── android.rs        #   Android: JNI context and the video surface under the app's
│   │   ├── media3.rs         #   Android: Media3 (ExoPlayer) behind the same API
│   │   └── libmpv/           #   runtime-loaded libmpv: core, event thread, video output
│   │       ├── embedded.rs   #     libmpv in the calling process (what the host runs; `TABBYFIN_PLAYER=embedded` in the app)
│   │       ├── video.rs      #     the render thread and what it publishes to the UI
│   │       ├── opengl.rs     #     what the GPU outputs share: render context, texture ring, render loop
│   │       └── angle.rs, wgl.rs, d3d11.rs, egl.rs   #  the Windows (ANGLE, WGL, shared D3D11 textures) and Linux (EGL, Vulkan memory) outputs
│   └── app/                  # the eframe binary, `tabbyfin` (§3.1)
└── docs/
```

**Why this split:** `jellyfin` and `player` can be built and tested on their own. For example, `cargo run -p jellyfin --example smoke` can run against a real server. That keeps UI changes confined to `app`.

### 3.1 The app crate

```
crates/app/src/
├── main.rs          the desktop binary: calls lib.rs's run
├── lib.rs           logging, player host check, wgpu setup, eframe::run_native (run, android_main); declares every module
├── app.rs           eframe::App: screens (restoring, sign-in, signed in), account switching; owns Services and the toasts
├── services.rs      Services: everything per signed-in session, AppEvent, Services::tick
├── task.rs          Task<T>: a tokio future whose result the UI polls; channel: repaint-on-send; Deadline: a timer
├── runtime.rs       the tokio runtime, plus `start` returning the JoinHandle
├── keys.rs          every key binding, and who gets a key: egui or the app
├── keyboard.rs      what a text field holds, for the soft keyboard, and revealing a field the keyboard covers
├── android.rs       what winit drops on Android, passed on to egui (insets, soft keyboard, Back), and calls into the activity (metered network, the downloads service, the multicast lock)
├── toasts.rs        notifications
├── nav.rs           Route, NavRequest
├── debug.rs         TABBYFIN_KEYS replay, TABBYFIN_ROUTE parsing (compiled in debug builds only)
├── browse.rs        the keyboard cursor and its egui wiring
├── smooth_scroll.rs the shelves' glide, touch flings (a row's, and a page's coast), and the wheel's instant step with animations off
├── layout.rs        touch and the layout size (compact, medium, expanded) by the window's width; touch targets
├── motion.rs        animations: page entry, the shelves' stagger, image fades, toggle pops, the player's prompt and controls
├── config.rs, credentials.rs, session.rs, markers.rs
├── update.rs        the update notice (§6, Update check)
├── item_menu.rs, tracks.rs   pure logic (marks, episode lookup, track choices) and the playlist edit queue
├── playback.rs, syncplay.rs, remote.rs, live.rs, cast.rs, downloads.rs   services
├── images.rs, trickplay.rs   textures
├── i18n.rs          the interface's language: `tr!`, the Fluent loader, the system language
├── theme.rs         appearance: theme, text size, zoom, animations, over_video; `theme::apply` is called at launch
├── window.rs        the window as it opens (title, icon, app id, sizes) and its saved placement
├── desktop/         desktop only: the display kept awake, the OS's media controls, the window's title and the taskbar's progress while a video plays (§6)
├── ui_tests/        the headless UI tests (egui_kittest)
├── widgets/         text (Load<T>), card, image, shelf, menu, popup, select, dialog, button, state, mascot, video, subtitles (cues a player leaves to the UI)
└── views/           mod (Page, PageCx, open), shell, casting (the cast panel and the now-casting bar), home, login, search, libraries, library, value_filters, item, downloads, settings, player (with its touch gestures and phone controls), dialogs; item has its phone header in item/compact.rs
```

**Models:** we write the serde DTOs by hand and keep them to the fields we need. Every field is `Option` or `#[serde(default)]`, and unknown fields are ignored. Generating code from the full OpenAPI spec would create a huge, churny surface. Swashbuckle v10 in 12.0 already changed the generated document once. If we later want generated code, we generate it from the 12.x spec.

---

## 4. Jellyfin integration

### 4.1 Authentication (changed in 12.0, important)

Jellyfin 12.0 **disables legacy authorization by default**, and existing installs are migrated to it too (PR #15559). The plan is to remove the old methods completely in a later release. Only two methods are accepted:

- The `Authorization` header with the `MediaBrowser` scheme:
  ```
  Authorization: MediaBrowser Client="tabbyfin", Device="<hostname>", DeviceId="<stable uuid>", Version="<crate version>", Token="<token>"
  ```
- The `ApiKey` query parameter, for cases where we can't set a header.

**Never use any of these:**
- The `X-Emby-Authorization`, `X-Emby-Token`, or `X-MediaBrowser-Token` headers.
- The `api_key` query parameter. It's lowercase and legacy, and many older client examples still use it.
- The `Emby` scheme.

We generate `DeviceId` once and save it to the config. Jellyfin uses it to identify the session.

The client follows a redirect only within the server: the same host, on the same scheme and port or up from HTTP to HTTPS. Anything else fails the request, because a redirect carries the header along on the same host and a 307 or 308 carries the body, which at sign-in is the password.

The `/emby/*` and `/mediabrowser/*` route prefixes were also **removed** in 12.0. We only use bare paths.

### 4.2 Endpoints for v1

All of these exist in the 12.2 OpenAPI spec and none are marked obsolete (checked against `jellyfin-openapi-stable.json`, version 12.2.0).

| Purpose | Endpoint |
|---|---|
| Probe the server | `GET /System/Info/Public` |
| Log in | `POST /Users/AuthenticateByName` `{Username, Pw}` returns `AccessToken` and `User` |
| Quick Connect | `GET /QuickConnect/Enabled`, then **`POST`** `/QuickConnect/Initiate` (the `GET` form was **removed in 12.0**), then poll `GET /QuickConnect/Connect?Secret=`, then `POST /Users/AuthenticateWithQuickConnect` |
| Log out | `POST /Sessions/Logout` |
| Current user | `GET /Users/Me` |
| Libraries | `GET /UserViews` |
| Library contents | `GET /Items?ParentId=&IncludeItemTypes=&Recursive=&SortBy=&StartIndex=&Limit=&Fields=` |
| Continue watching | `GET /UserItems/Resume` |
| Remove from Continue Watching | `POST /UserItems/{itemId}/UserData` with `{"PlaybackPositionTicks":0}` (only the fields sent change; the same body with the old ticks is the undo) |
| Authorise another device | `POST /QuickConnect/Authorize?code=` (any signed-in user; `404` unknown or expired code, `401` Quick Connect off or a dead token: the dialog asks `GET /QuickConnect/Enabled`, false says Quick Connect is off, true is the usual session end, and that request failing on its own, say the network dropping, shows its own error and ends nothing). Offered only when `GET /QuickConnect/Enabled` is true |
| Servers on the LAN | UDP broadcast of `Who is JellyfinServer?` to port 7359 (`AutoDiscoveryHost` in the server); answers are JSON `{Address, Id, Name, EndpointAddress}`, sent to the asker. `crates/jellyfin/src/discovery.rs`, listed on the sign-in screen. Broadcasts leave by the default route only (no interface listing without a new dependency). Anyone on the network can answer, so replies are bounded (datagrams read, servers returned, name and address lengths), only `http(s)` addresses without user info, query, fragment or port 0 count (kept as the URL parser normalises them), names lose control and text-direction characters, ids are bounded, a row is a server id *and* address, one sending address gets at most four rows, replies from the address they advertise go first when the list is cut at its cap (so one host naming 32 addresses can't push a real server out; a server advertising a proxy's hostname shows after them), and a read error doesn't end listening |
| Next up | `GET /Shows/NextUp` |
| Latest | `GET /Items/Latest?ParentId=` |
| Item detail | `GET /Items/{itemId}` |
| Seasons / episodes | `GET /Shows/{seriesId}/Seasons`, `GET /Shows/{seriesId}/Episodes?SeasonId=` |
| Images | `GET /Items/{itemId}/Images/{imageType}?tag=&fillWidth=&quality=` |
| Playback info | `POST /Items/{itemId}/PlaybackInfo`, sending a DeviceProfile that allows direct play of everything, plus an HLS H.264/AAC transcoding profile for when the server won't direct play |
| Stream | `GET /Videos/{itemId}/stream?static=true&MediaSourceId=` (mpv opens this URL) |
| Transcode | The source's `TranscodingUrl` (`/videos/{itemId}/master.m3u8?…`), without its `ApiKey`: the `Authorization` header covers the playlists and segments. `DELETE /Videos/ActiveEncodings?deviceId=&playSessionId=` after the stop report |
| External subtitles | `GET /Videos/{itemId}/{mediaSourceId}/Subtitles/{index}/Stream.{format}` |
| Subtitle search | `GET /Items/{itemId}/RemoteSearch/Subtitles/{language}` (a three-letter code; `isPerfectMatch` is sent only to narrow it) and `POST /Items/{itemId}/RemoteSearch/Subtitles/{subtitleId}`, both behind the *subtitle management* permission (`Policy.EnableSubtitleManagement` of `/Users/Me`; administrators don't have it unless it's on), in 10.11 and 12.2 alike. The download answers `204` even when it failed, and refreshes the item in the background, so the dialog reads `/Items/{id}` again until an external subtitle more shows up. The server lists no providers: an empty answer is *nothing found* or *no provider* |
| Reporting | `POST /Sessions/Playing`, `/Sessions/Playing/Progress`, `/Sessions/Playing/Stopped` |
| Watched state | `POST` / `DELETE /UserPlayedItems/{itemId}` |
| Session websocket | `GET /socket` upgraded to a websocket, with the same `Authorization` header (works on 10.11 and 12.2). Answer `ForceKeepAlive` with a `KeepAlive` every half interval; reconnect with backoff. `POST /Sessions/Capabilities/Full` after each connect. Pushes `UserDataChanged`, `SyncPlay*` and remote-control messages |
| Remote control | Capabilities with `SupportsMediaControl` and the general commands we handle in `SupportedCommands`. The server then forwards `Play` (item ids, already expanded from series and seasons; `PlayNow`, `PlayNext`, `PlayLast`, `PlayShuffle`), `Playstate` (pause, seek, stop, next…) and `GeneralCommand` (volume, mute, tracks, fullscreen, `DisplayMessage`; every argument a string) messages. Unadvertised general commands still arrive and are ignored. `remote.rs` in both crates |
| Server clock | `GET /GetUtcTime`: request reception and response transmission times, for an NTP-style offset (`ServerClock`) |

We use the user-scoped routes without a userId, such as `/UserViews` and `/Items`. The old `/Users/{userId}/Items` and `/Users/{userId}/Views` routes are **not in the 12.x spec**.

### 4.3 Other 12.x behavior changes to handle

- **Playlist entries (10.11 and 12.2):** an entry's `PlaylistItemId` is the item's own id, and 12.2 adds an item already in a playlist a second time (10.11 skips it), so the copies can't be removed separately. *Add to playlist* checks for the item first. Other users' shared playlists report `CanDelete: true` but answer 403 to added items and 404 to renames. `POST /Playlists` without `IsPublic` makes the playlist visible to every user, so the app sends `false`; *Edit* shares it.
- **Resolution filters (10.11 and 12.2):** `GET /Items` with `is4K=false` matches nothing on either version, and 12.2's `isHd=true` also returns the hidden items of a movie's alternate versions. The library filters use `minWidth` / `maxWidth` instead, which 12.2 applies to an item's widest version and 10.11 to its first. Found while building the library filters.
- **Version order (10.11 and 12.2):** `PlaybackInfo` lists a movie's versions in a different order on each: the dev server's Test Movie comes back 4K, 1080p, 720p on 10.11 and 1080p, 4K, 720p on 12.2. The app plays the first, as the web client does, so the same movie starts in a different version. Found clicking through the app on 10.11.
- **Direct play needs subtitle profiles (12.2):** a `PlaybackInfo` device profile without `SubtitleProfiles` gets `SupportsDirectPlay: false` on every source in 12.2 (10.11 still allows direct play). The app's profile always lists them. Found while capturing test fixtures.

Source: the 12.0 release notes, plus 12.1 and 12.2, which only contained bug fixes.

| Change | What we do |
|---|---|
| `GET /Items` now applies `Recursive` on its own when filters are combined with `IncludeItemTypes`. The same query can return different results than on 10.11. | Always pass `Recursive` explicitly so behavior doesn't depend on the server version. |
| `PlaybackPositionTicks` was **removed from `MediaSourceInfo`**. | Read the resume position from `item.UserData.PlaybackPositionTicks`. |
| Episodes can have several versions now, not only movies. | Treat `MediaSources.len() > 1` as normal for any video, and show a version picker. |
| Image endpoints **no longer upscale** beyond the source resolution. | Don't assume we get the size we asked for. Scale on the client and keep the aspect ratio. |
| Name sorting now uses `SortName` / `CleanName`. | Don't re-sort on the client. Trust the server order. |
| Endpoints missing from the OpenAPI spec, or marked obsolete there, may be removed in any major release. | Only use endpoints that are in the spec and not obsolete. Re-check this list against the spec on every major Jellyfin release. |
| `UserDto.HasPassword` is obsolete. | Don't use it to decide whether to show a password field. Always show the field. |
| While starting up, `/System/Info/Public` answers with plain text ("Jellyfin Server is loading") or a partial object. Seen on the dev server. | Show a "server is starting" state rather than "not a Jellyfin server", and retry. |

**Checked on the dev server (12.2):**
- `api_key` and `X-Emby-Token` return 401. `ApiKey` and the `MediaBrowser` header work.
- `GET /QuickConnect/Initiate` returns 405, while `POST` works.
- The static stream endpoint also answers without auth. We still always send the header.

### 4.4 Minimum server version: 10.11

- Every endpoint in §4.2 exists in 10.11, including `POST /QuickConnect/Initiate` (checked against 10.11.11).
- 10.11 introduced the `EnableLegacyAuthorization` switch. So 10.11 is the oldest version where we can turn off legacy auth on a test server and prove we don't depend on it.
- The 12.0 release notes support direct upgrades from 10.10.7 and 10.11.x, so 10.10 users have an easy path forward.
- We read `Version` from `/System/Info/Public` at connect time. Servers older than 10.11 get a clear "please upgrade" message instead of failing in odd ways.

### 4.5 Units and paging

- Positions are measured in **ticks**, where 1 tick = 100 ns. One `Ticks` newtype handles conversion to and from `Duration`, so units are never mixed by hand.
- Library grids load page by page with `StartIndex`/`Limit` as the user scrolls, drawing only the rows on screen (`ScrollArea::show_rows`).

---

## 5. Playback architecture

Video plays **inside the app** through libmpv; there's no separate mpv window. `docs/in-app-video.md` explains how frames reach the window on each OS: GPU texture sharing on Windows and Linux, software frames on macOS and as the fallback.

### 5.1 libmpv embedding

- **Loading:**
  - `player::libmpv` loads libmpv at runtime (`dlopen`), so building needs no libmpv.
  - When libmpv is missing, playback shows an error saying how to install it.
- **Threads:**
  - mpv runs on its own threads.
  - An event thread turns libmpv events into `PlayerEvent`s.
  - A render thread draws frames for the UI.
- **Isolation from the user's mpv setup:** the embedded mpv never loads `mpv.conf`, scripts or key bindings (`config=no`, `load-scripts=no`, `osc=no`, `input-default-bindings=no`). The app draws its own controls, and user scripts such as uosc would otherwise draw theirs into the video.
- **Loading a file:** every option is set as a property, because the argument list of `loadfile` changed in mpv 0.38.
  1. `http-header-fields` carries the `Authorization` header, so the stream URL contains no token. The URL itself is kept to the server (`Client::transcode_url` refuses one that leaves its origin or path), but mpv sends the header with every request it makes for the file, so a playlist or redirect the server writes can still send it to another host (`ROADMAP.md` 6.6).
  2. Then `force-media-title` and `start`, followed by `loadfile`.
  3. After `file-loaded`, `sub-add` for each external subtitle. These requests are authenticated by the same header.
- **Observed properties:** `time-pos` (throttled to about once a second), `duration`, `pause`, `volume` and `mute`.
- **Hardware decoding:** `hwdec=auto-safe` on the GPU video paths, so frames stay on the GPU where mpv has an interop for the render context (`d3d11va` through ANGLE on Windows, `nvdec` anywhere), and `auto-copy-safe` on the software path. The log says which decoder each file got (`video decoding: …`).
- **mpv's log** is forwarded to ours at `warn` level. `TABBYFIN_MPV_LOG=v` (or any mpv level) shows more.

### 5.1b The player host process

libmpv doesn't run inside the app. `Player::spawn` starts this same executable again as `tabbyfin --player-host` (`crates/player/src/host.rs`). That process runs libmpv and the video output described above, and the app talks to it over its stdin and stdout (`remote.rs`, `wire.rs`). An mpv or GPU driver crash then only kills the player process.

Android is the exception (an app can't start its own executable again): the player runs in the app, and it's Media3's ExoPlayer by default, with libmpv as a setting (`docs/android.md`). Both draw into a SurfaceView under the app's transparent surface (`VideoOutput::draws_itself`); Media3 takes the same mpv commands and properties (`media3.rs`) and hands its subtitle cues to the UI (`PlayerEvent::Cues`, `widgets/subtitles.rs`).

- **Messages:** length-prefixed JSON headers with an optional binary payload.
  - App to host: first `Start` with what the app's renderer can draw (`VideoImport`: pixels only, Vulkan memory for a device UUID, or D3D11 textures for a DX12 adapter LUID), which picks the host's video output; then mpv commands, properties (each answered with a reply) and the on-screen size.
  - Host to app: player events, replies and frames.
- **Frames:**
  - **Software:** the RGBA pixels (opaque, tightly packed) go as the payload. Only the newest frame is sent, so a slow app skips frames instead of queueing them.
  - **Windows:** only the D3D11 texture's id and the name of its NT handle are sent; the app opens it by name on its D3D12 device. The host keeps the handles of the last 6 frames it sent, so a texture's name still opens after a resize has retired its ring.
  - **Linux:** the Vulkan memory fd of each image is passed once over a socket pair (`SCM_RIGHTS`; the host inherits its end as `TABBYFIN_PLAYER_FD`). The app keeps the newest 8 for frames to come, and each frame holds its image's fd (`Arc<OwnedFd>`) until the UI has imported it, so it can't be closed (or its number reused) under an import.
- **Logging:** the host logs plain lines to stderr. The app forwards them into its own log under the `player` target.
- **Crashes:** when the host dies without having finished, the app gets `EndFile(Error(HOST_CRASHED))` and `Exited`. The session ends as *lost*, the manager starts a new session (and host) at the same position, and the user sees "The player stopped unexpectedly. Restarting it…". After three tries the error says the player keeps crashing. Once the host's output has ended, what was waiting for an answer fails and so does every request made after, at once (`remote.rs` closes its waiting lists under the lock new requests take), so a property read of the info overlay can't stall the session's loop.
- **Lifetime:** the host exits when its stdin closes, which happens when the app drops the player or exits. It's also killed when the app drops it.
- **`TABBYFIN_PLAYER=embedded`** runs libmpv inside the app as before, for debugging.

Tested: software video on Linux and ANGLE/D3D11 with d3d11va on Windows (AMD) through the host, with GPU frames on both and the WGL path on Windows. Killing the host mid-play on both resumes playback in a new one. Linux GPU frames through the host are confirmed on WSL's llvmpipe (forced GPU path), in-process too.

### 5.2 Threading and reporting

1. The session runs on tokio. It forwards `PlayerEvent`s into `NowPlaying` — the state the player page draws and controls (`services.playback`) — and it receives `UiCommand`s from that page: pause, seek, volume, tracks and stop.
   - After playback starts, it also looks up the item's versions and, for episodes, the next episode.
   - **Switching version** starts a new session of the same item at the current position. Any restart of the same item (a version, a track switch on a transcode, a dropped stream, the GPU fallback) carries the picture choices (`PlayOptions::picture`; `run_session` sets them on the new mpv, the tracks' ones once the file has loaded). On the same version that is the aspect, the deinterlace choice if the user made one (else it is worked out again from the stream), the second subtitle while its track is still there and the A–B loop's points; another version carries only the aspect, since its tracks, length and interlacing are its own. Another item starts fresh.
   - **Next episode** (button, Shift+N, or automatically when an episode plays to the end) starts a session for the next episode from its resume point.
   - **Chapters and segments** (`markers.rs`) are fetched with the details: chapters from the item (`Fields=Chapters`), segments from `GET /MediaSegments/{id}`.
     - The server only returns segments from provider plugins (e.g. Intro Skipper) that are enabled for the library. Without any, segments are guessed from chapter names: Intro/Opening/OP, Recap/Previously, Preview/Next Episode, Credits/Ending/ED/Outro/End Credits.
      - Settings → Integrations → Intro Skipper says whether the server has that plugin, read from `GET /Plugins`: *Available* when it's `Active` (or `Restart`), *Not active* when it's disabled, malfunctioned or unsupported, *Plugin not installed* when no listed plugin has Intro Skipper's id (`c83d86bb-…`) or name, and *Admin check required* when the account can't list plugins (`/Plugins` is the administrator's, so a 403 isn't a failure). Any version that is active counts, since a server can list more than one. Its refresh button asks again, *Open Jellyfin* opens the server's web root, a missing plugin gets the setup-guide link, and the skip actions below the status (*Settings → Integrations → Intro Skipper*) set what skipping does per kind of segment.
     - **Playback info** (`info.rs`, `I` or the settings menu's General tab): an overlay at the top left that lets clicks through. Its rows are how it plays (direct play, direct stream, or transcoding with the server's `TranscodeReasons` worded for people, read from the transcoding URL into `StreamInfo`), container, video codec, resolution, frame rate, bitrate and range, audio codec, channels and bitrate, the hardware decoder, dropped frames, seconds buffered and the output path (GPU zero-copy, GPU, software or the player's own surface). The server's media source gives most; while the overlay shows the page sends `UiCommand::PollInfo` once a second, the session answers with mpv properties (`Player::properties`, which crosses the host process as `Request::GetProperties` / `Message::Properties`), and mpv's numbers win for a transcode. Media3 has no properties, so only the server's rows show.
     - **Sleep timer** (General tab): off, 15, 30, 45 or 60 minutes, or the end of the item, in `PlaybackManager::sleep` (not saved). When due it pauses, so the position is reported, and turns autoplay off for that item; "end of item" lets the item finish and plays nothing after it: no queued item, autoplay or repeat, and the queue stays as it was. It belongs to the playthrough, so it survives a restart that continues it (a reconnect, another audio track on a transcode) and is taken away by a stop (the player's or remote control's), the end of the playthrough, the item played again and another item starting. A timer that comes due while no session is live (a reconnect waits, the next item loads) pauses the next one. A SyncPlay group has no timer, since a pause there is every member's, and one running when a group is joined is dropped; the menu's row is hidden, and `set_sleep` refuses, by one rule (`Services::sleep_timer_offered`: no group joined and no group's session playing). The menu shows the minutes left.
     - What happens at each kind of segment is a setting per kind under *Settings → Integrations → Intro Skipper* (`config::SkipActions`, read when a session starts into `NowPlaying::skip_actions`): *Ask* shows a "Skip intro" (recap, preview, ad, credits) button during the segment, with a ring that closes as it plays out (`widgets::countdown_pill`); *Skip* seeks to its end as it starts (once per segment, never in a SyncPlay group, and not before the player has reported its first position, so a session resuming at 40:00 isn't sent to the end of an intro that starts at zero) and shows a notice, "Skipped intro" with *Undo* (the resume prompt's pill, six seconds), which seeks back to the segment's start and doesn't skip it again, not even after a restart that continues the playthrough (a lost stream, another version or track, the GPU fallback: `PlayOptions::continues`), while the item starting over (repeat, played again) skips it again (the page keeps the skipped segments per playthrough, `PlayerPage::follow_session`); *Off* does neither. Intros, recaps, previews and ads default to Ask and credits to Off, where the up-next card (from the credits' start) does the offering; credits set to Ask get a button only while the card isn't showing, and Skip jumps to their end, which plays the next episode when autoplay is on. The old "skip intros and recaps automatically" switch (`auto_skip_intro`) is read once by `Config::load` into Skip for intros and recaps.
     - From the Outro segment, or 20 s before the end without one, an up-next card offers the next episode with *Play now* and *Cancel*. Cancel (or Esc) means the session ends at the end of the file instead of autoplaying. *Settings → Playback* turns autoplay off altogether.
     - PgUp/PgDn seek to chapter starts from our own list, so PgDn in the last chapter does nothing (mpv's `add chapter 1` would end the file).
   - Sessions are numbered, so when one replaces another, the old one's end doesn't close the new player.
   - The volume carries over between sessions and is saved in the config. On the desktop's mpv it goes to 150% (`volume-max`, `playback::volume_max`) and the slider marks 100%; reports to the server and remote control's `SetVolume` stay within 0–100, remote control's `VolumeUp` and `VolumeDown` step within the boost, and a cast stops at 100.
   - **Playback languages** (*Settings → Playback languages*): the device config seeds its known languages from the OS's preferred locales (Windows, macOS and Linux) or current locale (Android) when the list is first missing, and retries on a later launch when the OS exposes none. The user can add and remove languages, including clearing the list. Each of the movie, series and anime rows is one combined picker (`widgets/track_picker.rs`): its opener shows the audio choice on the left and the subtitle choice on the right, and its panel lists Jellyfin default, Original, Off and every language once, each with independent Audio and Subtitles buttons. Choosing the selected button returns that track to Jellyfin default, and the panel stays open while both are set. Known languages lead the language list; the Jellyfin default row names the server's own `UserConfiguration` audio and subtitle preferences (or says the server chooses per title) from the configuration the page already loaded. Anime takes its own defaults when marked with an Anime or Japanese Animation tag or genre, or when its original language is Japanese and its genre is Animation. An episode can inherit those signals and the original language from its series. *Original* uses the item's original language or, when that's missing, a track the server flags original; both need Jellyfin 12.x (`OriginalLanguage`, `IsOriginal`), and 10.11 sends neither (`BaseItemDto.cs` and `MediaStream.cs` on v10.11.11; both on 12.x), so there Original keeps Jellyfin's own selection. The metadata lookup runs with the negotiation and is bounded, so a slow server can't hold the start, and a downloaded copy uses its saved metadata without asking. A missing language falls back to the Jellyfin offer, each track on its own, so a delivered audio override survives a subtitle the server couldn't. Mandarin tags count as Chinese; Cantonese stays a language of its own. Explicit stream choices take priority. Streaming negotiates the selected version again with the chosen indexes so the requested tracks reach a transcode. Automatic overrides stay out of session reports to preserve Jellyfin's remembered track choices, even when one matches the server's own default. Downloads save an episode's series metadata for offline classification, and use that saved metadata even when online. The Chromecast receiver chooses its starting tracks.
   - **Audio output** (desktop mpv only; `player/src/audio.rs`): *Settings → Audio* saves an `AudioSettings` in the config. `run_session` sets its mpv properties before loading (`audio-device`, `audio-channels`, `audio-spdif`, `audio-exclusive`, `af`, `volume-max`), so a change is read when the next item starts. The device list is mpv's `audio-device-list`, read over the player host's wire (`Request::GetProperty`, answered by a `Reply` carrying the text) from a player started just for it (`player::list_audio_devices`) when the Audio section first comes on screen (the Settings column holds every section, so not when the page opens); a saved device missing from the list at playback is skipped and mpv uses its automatic one. Passthrough is one `audio-spdif` list of the formats switched on. The device profile for `PlaybackInfo` allows direct play of any audio codec, so passed-through formats are never converted on a direct play; a transcode's profile adds `eac3` to its audio codecs when E-AC-3 passthrough is on (`PlaybackInfoRequest::passthrough_eac3`), while DTS and TrueHD can't ride in its HLS stream.
   - **Network drops:** mpv's HTTP input reconnects by itself (`stream-lavf-o=reconnect=1,…`), which covers a server restart. If the stream still fails, or mpv hits EOF more than 10 s before the duration, the session ends as *lost* and the manager starts it again from that position after 2, 5 and 10 s ("Reconnecting…"), keeping the player up. Esc during the wait cancels it. Errors in the last 10 s aren't retried.
   - **Transcoding:** the server transcodes only when it won't direct play: above the *Settings → Playback → Max streaming bitrate* (sent as `MaxStreamingBitrate`), or when the user's policy forbids it.
     - The session then plays the HLS `TranscodingUrl` and reports `PlayMethod: Transcode`, and the player shows a "Transcoding" label.
     - The transcoding profile asks for H.264 in MPEG-TS segments, or with *Ask for HEVC* for `hevc,h264` in fragmented MP4 (HEVC in HLS needs it); servers that don't allow HEVC encoding fall back to H.264.
     - With the *Automatic* bitrate, the cap comes from timing `/Playback/BitrateTest` downloads before playing (80% of the measurement, none above 200 Mbit/s, reused for 10 minutes; on failure the fixed setting).
     - Subtitles the server delivers as files (`DeliveryMethod: External`, embedded text ones included) are added to mpv; image subtitles are burned in (`Encode`).
     - A transcode carries only the chosen audio track, so changing audio, or changing to or from a burned-in subtitle, restarts the session at the current position. The server picks the default audio by the user's language preference and names it in the URL (`AudioStreamIndex`), which the picker follows.
     - *Search for subtitles…* (`views/subtitle_search.rs`, from the Subtitles tab and the item page's More menu, for movies and episodes, when `UserDto::can_manage_subtitles`) downloads a result into the library. For what plays, `Services::add_downloaded_subtitle` loads the new stream with `sub-add` from `/Videos/…/Subtitles/{index}/Stream.{format}` and selects it, with no restart, in direct play; mpv numbers added files in the order they were added, so the session keeps that order (`StreamInfo::subtitle_files`) and matches the streams of the refreshed item to it by path (the new file can move the others' indexes). A transcode restarts with the new subtitle chosen, as any switch to a subtitle it doesn't carry does. The dialog's language picker is its one widget with focus: Tab, Shift+Tab and Escape on it (list closed) hand the keys back to the results without closing the dialog, Escape with its list open closes only the list, and Escape on the results closes the dialog.
     - *Sync subtitle…* lists the optional LAPSE plugin's subtitles from the Subtitles tab and playable items' More menu. A run writes a sidecar with a backup, or corrects the file in place for an extracted track. Tabbyfin applies only an already-aligned subtitle or an explicit `solid` verdict that LAPSE didn't flag as low-confidence, forced or unconfirmed; a run whose timing it couldn't confirm stays open for review in LAPSE, one that wrote nothing says the subtitle is unchanged, and one without a verdict at all (an older LAPSE) is not applied. A trusted result is matched after a rescan by its path (the same path for an in-place file), and the player takes the file in place when it can, otherwise resuming at the same position with the corrected track chosen and the old manual subtitle delay cleared. Settings → Integrations → Subtitle sync has the plugin's status (`/Lapse/Access`: available, no access, not installed, checking or failed, with a refresh button and a setup-guide link only while the plugin is missing). Settings → Subtitles keeps *Select corrected subtitle automatically* and *Reset manual subtitle delay after sync*, both on by default (`subtitle_sync_auto_select`, `subtitle_sync_reset_delay` in the config). Automatic selection off leaves the playing track and session alone and the item page's refreshed list for a manual pick; the reset off keeps the delay, and audio delay is never changed. Engines, confidence, output modes and bulk sync stay in the plugin's dashboard.
     - Subtitle position is mpv's `sub-pos` (100 at the bottom, lower is higher; the menu never goes below 100). It is an `Adjustments` field next to the size: set at session start, changed live with `SetSubtitlePosition`, carried to the next item, saved with the volume (`config.subtitle_position`) and set in Settings → Subtitles. Media3 draws cues in the UI, which lifts them by the same fraction of the picture's height.
2. It reports to the server:
   - `/Sessions/Playing` on start.
   - `/Sessions/Playing/Progress` about every 10 s, plus immediately on pause, seek, track change or a change of repeat or shuffle (every report carries `RepeatMode` and `PlaybackOrder`).
   - `/Sessions/Playing/Stopped` when playback ends, using the last known position.
3. When playback ends, pages that show watched state refresh: the stop bumps `services.user_data`, the counter pages watch (§6).

**The local play queue:** what plays after the playing item (*Play all*, remote *play next* and *last*, and the item menu's *Play next* and *Add to queue*). Those two entries show whenever something plays, is cast or is queued (`Services::queueing`, which `tick` hands the cards' menus through `menu::set_queueing`); a movie or episode goes in as it is, and a series, season, collection or playlist fetches its items on tokio (`item_menu::items_to_queue`) and `apply_menu_requests` queues them in order, with a toast. Adding while a lost stream waits to reconnect goes to the queue that's there, and the reconnect goes ahead. Previous (the player's button, Shift+P, the media key) goes back to what the queue played last and keeps the queue, with this item first in it again; with nothing played from a queue it plays the previous episode, which drops the queue as any other item does. The queue's history is Previous only for a solo session (`Services::solo_playback`): in a SyncPlay group or while casting it's the previous episode as ever, since the group's or the TV's queue is not the local one. Queueing something undoes dismissing the up-next card when it changes what plays next (the first item of an empty queue, or play next), so the queued item plays when this one ends; adding last behind a queue that has a front, or adding nothing, leaves the card as it was. In a SyncPlay group or while casting, `Services::enqueue` hands them to the group's or the TV's queue, as before. The queue is a `LocalQueue` (`local_queue.rs`: what's coming, what played from it, and the pure rules for adding, moving, removing and jumping), kept in step with the up-next card (`NowPlaying::next` is its front, else the following episode). The player's queue panel (`views/player/queue.rs`, the button beside the chapters, or Q) lists what plays and what's next and hangs from its button like the chapters menu; a click plays an entry, the round buttons move and remove it, and while it's open the panel reads Up and Down, Enter, Delete, Alt+Up and Alt+Down and Q or Esc itself. Repeat (off, all, one) and shuffle sit beside its label and are the queue's own (`LocalQueue`): *repeat one* plays the item again when it ends, from its start, in the version and with the audio and subtitle it was playing, *repeat all* starts the queue over from what played when the last entry ends (a lone item included, and ahead of the series' following episode, which plays only without repeat all), and shuffle mixes what's coming (never the playing item) and puts it back in order when turned off. The modes carry across queues and are `RepeatMode` and `PlaybackOrder` in every progress report, sent at once when they change (`UiCommand::SetQueueModes`); remote control's `SetRepeatMode` and `SetShuffleQueue` set them (and advertise them), a group's go to its own queue (`SyncPlay::set_repeat`, `set_shuffle`) and a cast ignores them. *Play from here* (the item menu of a season's episode or a playlist's entry, `item_menu_in`) plays that row from its resume point with the rows after it queued (`Services::play_from_here`, which goes through `play_all_with`, so a group or a cast gets the list as its queue). *Save as playlist…* under the panel's list (the last stop of its keys) opens `dialogs::SaveQueue`, which names the playlist for the show or item and makes it, through `Client::create_playlist`, of what plays and what's queued, in order. It's the solo player's: a group's queue is in the SyncPlay panel, a cast's on the TV.

**Ownership and events:** each session sends its updates through a `task::channel` that `Services::tick` drains into `NowPlaying`, and handles the end there (autoplay, reconnect, the events below). A session is detached on tokio rather than a `Task`, so it outlives the screen that started it and still reports its stop after sign-out: `Services::end` stops the current one, dropping the manager stops any left and saves the volume, and quitting (`Services::shut_down`) waits up to 3 s for the stop reports. `AppEvent::PlaybackStarted` and `PlaybackEnded` open and close the player page; failures and notices are toasts. Reconnecting after `Ended::Lost` waits on a `task::Deadline` (2, 5, 10 s), cancelled by stopping playback.

### 5.3 Shipping libmpv

| Platform | libmpv |
|---|---|
| Linux | The system's `libmpv2` for the `.deb` (which depends on it, on `libvulkan1`, and on the Wayland, xkbcommon and X11 libraries winit loads at runtime) and the tarball. The AppImage bundles it with the libraries it needs (`packaging/appimage.sh`, with linuxdeploy pinned in `packaging/linuxdeploy.lock`), leaving out what has to match the system (glibc, GL, X11/Wayland, the Vulkan loader) and forcing in `libjack` and `libusb`, which linuxdeploy's exclude list skips but plenty of desktops lack. The app looks for libmpv in `../lib` next to its executable (the AppImage's `usr/lib`), any version, before the system's. The AppImage is built in an Ubuntu 22.04 container (`packaging/appimage-docker.sh`, `mise run package:appimage`, a CI job of its own), so it needs glibc 2.35 and carries that release's mpv 0.34 (`libmpv.so.1`). The Flatpak (`packaging/flatpak/`, app id `io.github.lgpy.tabbyfin`, freedesktop 26.08 runtime) builds mpv 0.41 itself, with libass and libplacebo, on the runtime's FFmpeg; the runtime's codecs-extra extension supplies H.264, HEVC and the rest. Its Rust crates are listed in `packaging/flatpak/cargo-sources.json` because the build is offline: regenerate it with `mise run flatpak:sources` whenever `Cargo.lock` changes. It builds with the SDK's Rust (1.98 for 26.08), so the code must not need anything newer. |
| Windows | `libmpv-2.dll` next to `tabbyfin.exe` in the zip. It's a shinchiro build, pinned with its checksum in `packaging/mpv.lock` and fetched by `packaging/fetch-libmpv.sh`. The zip also carries ANGLE (`libEGL.dll`, `libGLESv2.dll`) and its MinGW runtime DLLs, MSYS2 builds pinned in `packaging/angle.lock` and fetched by `packaging/fetch-angle.sh`, for zero-copy video. |
| macOS | Not bundled yet. The app looks in Homebrew's folders, so `brew install mpv` makes playback work. Bundling `libmpv.dylib` is still to do. The app is ad-hoc signed, not notarized. |

**App icon:** the mascot traced from the drawing, as a vector: `packaging/tabbyfin.svg` is the source (the rest pose from `packaging/mascot/jelly-logo.svg`, cropped square), and the PNGs and the `.ico` are rendered from it. `packaging/tabbyfin.png` (512×512) is what's shipped, and `packaging/tabbyfin-artwork.png` is a 1024×1024 render for anywhere that wants it bigger. The top bar shows `crates/app/assets/logo.png`, a 128×128 render embedded in the binary (the image cache uploads one mip level, so the 512 px one would alias at 40 px). Linux installs the PNG as the 512×512 hicolor icon (the `.deb`, the AppImage, the Flatpak; the tarball carries it). Windows uses `packaging/tabbyfin.ico`, embedded in `tabbyfin.exe` as icon resource 1 by `crates/app/build.rs` (Explorer uses it; the window itself gets `packaging/tabbyfin.png` through eframe, and the installer's shortcuts use the `.ico` file). macOS gets `tabbyfin.icns`, made from the PNG with `sips` and `iconutil` when `package.sh` builds the bundle. After changing the SVG, render them again with resvg (`cargo install resvg`), each `.ico` size drawn at its own size so the small ones stay sharp:

```sh
resvg -w 512 -h 512 packaging/tabbyfin.svg packaging/tabbyfin.png
resvg -w 1024 -h 1024 packaging/tabbyfin.svg packaging/tabbyfin-artwork.png
resvg -w 128 -h 128 packaging/tabbyfin.svg crates/app/assets/logo.png
for z in 256 128 64 48 32 16; do resvg -w $z -h $z packaging/tabbyfin.svg /tmp/icon-$z.png; done
convert /tmp/icon-{256,128,64,48,32,16}.png packaging/tabbyfin.ico
```

**Pinned downloads** (`packaging/mpv.lock`, `angle.lock`, `linuxdeploy.lock`) go through `packaging/download.sh`, which tries our copy first (the repo's `deps` release, one asset per file, named by its SHA256; fetched with `gh` and CI's token while the repo is private), then the original URL, and checks the checksum either way. What it verifies is kept per machine in `$TABBYFIN_DEPS_CACHE` (`~/.cache/tabbyfin/deps`), so a second checkout doesn't download it again. After changing a lock file, `mise run deps:mirror` uploads the new file. The Flatpak's sources (libass, libplacebo, mpv, crates) aren't mirrored: Flathub-style builds fetch them from their projects.

`packaging/THIRD_PARTY.md` holds the licenses and source information of the bundled third-party software (mpv, ANGLE, and the egui stack's fonts and icons), and ships in the packages.

**Builds:** `.github/workflows/ci.yml` runs clippy and the tests on all three OSes. On a `v*` tag, or when started by hand, it also packages all four targets:
- Linux `.tar.gz` and `.deb`, the AppImage (built in Ubuntu 22.04), and a Flatpak bundle (`packaging/flatpak/build.sh`)
- Windows `.zip`, and an installer from the same files (`packaging/tabbyfin.iss`, Inno Setup 6, built by `packaging/installer.sh`): per-user install without admin rights, Start-menu and optional desktop shortcuts, an uninstaller, upgrades in place
- macOS arm64 and x86_64 `.zip`

A tag also creates a draft GitHub release with these files. Locally, `mise run package` packages Linux (`package:appimage` and `package:flatpak` build those two), and `mise run ci:build` builds every OS on CI.

---

### 5.4 SyncPlay

`syncplay.rs` holds the group this session is in.

**Jellyfin's protocol:** the server keeps a group (its members, a shared play queue, and a state: idle, waiting, paused or playing). Clients send requests over HTTP: `POST /SyncPlay/New`, `Join`, `Leave` and `GET /SyncPlay/List` for groups; `Pause`, `Unpause`, `Seek`, `Stop`, `NextItem`, `PreviousItem` for playback; `SetNewQueue`, `Queue`, `SetPlaylistItem`, `RemoveFromPlaylist`, `MovePlaylistItem`, `SetRepeatMode`, `SetShuffleMode` for the queue; `Buffering`, `Ready`, `SetIgnoreWait`, `Ping` for readiness. The server answers on the session websocket with `SyncPlayGroupUpdate` messages (joined, left, state and queue changes) and `SyncPlayCommand`s (Unpause, Pause, Seek or Stop, each with a `When` in server time and a `PositionTicks`). Clients estimate their offset from the server's clock with `GET /GetUtcTime` (NTP-style, keeping the lowest-latency sample) and run each command at its moment. All of these are in the 12.2 spec and none are obsolete.

The flow here:

1. **Joining:** the SyncPlay panel in the top bar lists groups (`/SyncPlay/List`), creates one or joins one. The server confirms with a `GroupJoined` update on the websocket. While in a group, the server clock is sampled (4 samples, then one a minute) and the ping is reported. Requests go out one at a time, in the order they're made, so a `Ready` never overtakes its `Buffering`.
2. **Starting something** while in a group (Play on an item page, next episode…) doesn't play locally: `Services::play` hands it to SyncPlay, which sends `SetNewQueue` (the item, plus the next episode for episodes). Next and previous, from the player or a remote, are requests on the group's own queue, and the player's buttons show only when that queue has an entry there (`Services::can_skip`), counted from the entry the group is on when nothing is loaded here (after a stop, or this member's item ended) so an entry queued since has a Next. On repeat one the server doesn't move, it announces the same entry again, and that's what Next does. A member whose item fails to load or play leaves the group, so it doesn't keep the others waiting.
3. **Queue updates:** when the queue's current entry changes, every member (this one too) loads it paused at the group's position (`PlayOptions::start_paused`, `group_item`), reports `Buffering`, then `Ready` after mpv's first `playback-restart`. An update that plays the current entry now (`NextItem`, `PreviousItem`, `SetCurrentItem`, `NewPlaylist`) does so even when that entry is already loaded (repeat one): a started player seeks back, paused, and reports `Ready`. Queue edits (`Queue`, `MoveItem`, `RepeatMode`…) never reload it.
4. **Commands** arrive with a `When` in server time. The app waits for it on tokio, not on the UI's frames (which can be 16 ms apart, more on a slow renderer), and sends the command straight to the player from there:
   - `Unpause`: seek to the group's position if more than 0.4 s off, wait until `When`, then unpause. If it arrived late, seek ahead by the lateness and unpause now.
   - `Pause`: at `When`, pause and seek to the group's position.
   - `Seek`: pause, seek, report `Buffering`, and `Ready` after the restart; the server then unpauses everyone.
   - `Stop`: stop playback. A later `Seek` or `Unpause` for that entry loads it again here; not after this member's own copy ended, which others' pauses and seeks leave alone.
5. **Local controls** in a group session (`Services::control`): pause, seek and stop become `/SyncPlay/Pause`, `Unpause`, `Seek` and `Stop` requests, so they apply to everyone. Esc stops playback for the group, as in the web client. Volume and tracks stay local.
6. **End of an item:** each member sends `NextItem`; the server advances the queue once, and the next item arrives as a queue update. Local autoplay is off in a group.
7. **Drift correction:** after an Unpause, the group's timeline is "position P at local instant T". Once a second, the local position (mpv's last report plus the time since, at the current speed) is compared with it:
   - Under 80 ms off: normal speed.
   - Up to 1.5 s: play up to 5% faster or slower (0.25 speed change per second of drift); mpv keeps the pitch.
   - More: seek to the group's position.
   - In WSL with software rendering, a member drifts up to about 0.4 s while playback warms up, is back within 0.1 s after about 8 s, and stays within ±70 ms after that.

8. **Local reloads:** another version, or a transcode restarted for other tracks, reloads the item here only (`NowPlaying::reload` → `SyncPlay::reload`): report `Buffering` (the server pauses everyone and keeps the group's position), load paused as the same queue entry, report `Ready` once loaded (the server resumes everyone, or first has this member seek if it landed elsewhere). The old session stops being watched first, or it would answer `Ready` at once.
9. **Leaving:** signing out, switching accounts and quitting leave the group first.
10. **The queue:** the SyncPlay menu lists the group's queue (names fetched by id) with the playing entry marked: `SetPlaylistItem` plays an entry, `MovePlaylistItem` and `RemoveFromPlaylist` edit it, `SetShuffleMode` and `SetRepeatMode` set the modes. The changes come back as queue updates to everyone.

### 5.5 Casting

Casting goes to Jellyfin's own receiver app on a Chromecast or Google TV (jellyfin-chromecast), which does the Jellyfin work itself: `PlaybackInfo` with its own profile, progress reports with our token, the next episode. The app is its remote. `docs/chromecast.md` has the protocol and the reasons.

- **`crates/cast`** speaks CASTV2 itself, on tokio and rustls with the ring provider (no aws-lc-rs, for Android), with a hand-written protobuf codec. `Channel` is one TLS connection: a task owns the socket, sends `PING` every 5 s, answers the device's, calls the connection dead after 15 s of silence, and matches replies to requests by `requestId`; what it doesn't consume comes out on a stream. `jellyfin.rs` is the receiver's contract as types: `Command` lists only the commands the receiver handles, since an unknown one throws on the TV.
- **`cast.rs`** is `services.cast`. Discovery (mDNS, `_googlecast._tcp`) runs while signed in. A cast's connection runs on tokio (detached, so a *Stop* or *Disconnect* still reaches the TV after the services go) and reports through a `task::channel` into `Casting`, the state the player draws: item, position (extrapolated between reports), pause, tracks, the TV's volume. Every message carries the session's credentials; a loopback server address is replaced by the server's `LocalAddress`, which the TV can reach.
- **The redirects:** while casting, `Services::play`, `play_all_with`, `enqueue`, `control`, `play_next`, `play_previous`, `change_audio`, `change_subtitle` and `reload` go to the TV, as a SyncPlay group takes them with `in_group()`; remote control from the dashboard goes through the same entry points. Volume and mute are the TV's (`SET_VOLUME`); speed, delays and subtitle size aren't sent.
- **Handover:** casting while something plays here stops it and, once its stop is reported, plays it on the TV at its position, version and tracks, with the queue after it.
- **Casting and SyncPlay don't mix:** the cast button is off in a group, and joining or starting one while casting asks to stop the cast first.
- **Ending:** *Stop casting* stops the receiver; *Disconnect, and leave it playing* and quitting leave it playing; signing out stops it, since the receiver holds the session's token.
- **Staying connected:** a dropped connection is retried on tokio inside the connection task, with the command channel kept, so the session and its UI carry on: 1 s, 2 s, 4 s, 8 s and 16 s waits, five tries, and *Stop* or *Disconnect* ends it at once. Each try asks the device's `GET_STATUS` and, if the receiver still runs, joins it and sends `Identify`, whose answer restores the item and position; a receiver that's gone ends the cast as stopped, and exhausted tries use the *Lost the connection* error. The bar and the controller say *Reconnecting to <TV>…* meanwhile. A device whose mDNS `rs` names Jellyfin gets *Reconnect* in the panel instead of *Cast to* (no connection per device, and nothing reconnects by itself). When another sender takes over, the standard `MEDIA_STATUS` is followed once the custom messages have been quiet for 3 s, and until our own flow again. Offline sessions start no discovery and offer no casting.
- **Android:** the phone runs the same sender. Discovery holds a `WifiManager.MulticastLock` (`CHANGE_WIFI_MULTICAST_STATE`) through `android.rs`'s JNI calls, taken by a guard in `cast.rs` while the browse runs and released when it's dropped; the hardware volume keys set the TV's volume while casting (`MainActivity.dispatchKeyEvent` → `nativeCastVolume`, a step a press, the app's `cast_volume_step` on the next frame), and Android has them otherwise; and the connection never waits on a frame, so it carries on in the background, where its updates wait in an unbounded channel until the app draws again.

### 5.6 Downloads

`downloads.rs` keeps an account's downloads: original files only, from `GET /Items/{id}/Download`, which the server allows per user (*Allow media downloading*, sent as each item's `CanDownload`, which list queries must ask for with `Fields=CanDownload`).

- **On disk:** `config::downloads_dir()` (the platform's local data dir, not the cache; on Android the app's external files dir, `getExternalFilesDir`, through `TABBYFIN_DOWNLOADS_DIR`), one folder per account and one per item: `item.json` (the item with its chapters, the media source from a `PlaybackInfo` at download time, the segments), `media.<container>` (`.part` until it's complete), the external subtitles, and the poster and backdrop. A finished media file is what makes a download done: one this version finished is checked against the length `item.json` records as the transfer counted it (`verified_size`, written before the file takes its name), and one cut short is queued again at launch; a download from before that was recorded is done when its file exists and isn't empty, since its `size` was only what `PlaybackInfo` said. Whatever `index.json` (the account's queue, with queued, paused and failed states) says, and a finished item is read from its `item.json` rather than the queue's copy (one that finished with no frame to save the queue after it is still listed there as it was asked for).
- **Transfers:** `Services.downloads`, two workers on tokio, aborted when the services are dropped. Each worker takes the next waiting item from the queue it shares with `Downloads` itself, so the queue moves on with no frame drawn (an Android app in the background draws none). A `.part` of N bytes resumes with `Range: bytes=N-` and, as `If-Range`, the `ETag` or `Last-Modified` its first response gave (kept beside it in `.part.validator`): a 206 carries on, and a 200 (a file replaced on the server, or one that ignores ranges) or a 416 starts over. The server's answer decides that, not the size `PlaybackInfo` gave, which only feeds the free-space check and the bar (a total the bytes pass is dropped rather than shown past full), and the transfer ends when the bytes reach the server's own length. A transfer with no bytes for 30 s, the wait for the response's headers included, stalls (`Error::Stalled`) rather than hanging; the worker tries a stall again twice, 5 s apart and each time from the `.part` (cancelling or pausing ends the wait), and only then fails the item, and no other error is retried. The file is synced to disk before it takes its final name. `index.json` is written on a blocking thread, each snapshot numbered so that an older one never replaces a newer one, and a session's end (`pause`, from `Services::end` and from drop) writes the last one directly. Progress comes back over a `task::channel`, at most four times a second; finished and failed ones become toasts. Signing out or switching accounts leaves the unfinished ones queued for that account's next sign-in.
- **Android:** while any worker runs, a foreground service (`DownloadService.java`, type `dataSync`, with a partial wake lock) keeps the process alive in the background, its notification showing the first transfer's progress and how many are to come; the workers start and stop it (`android::downloads_notice`). Swiping the app away ends the process (`MainActivity.onDestroy`), and the next launch resumes from the `.part`. *Download over Wi-Fi only* (Settings › Downloads, on by default) holds the workers while `MainActivity`'s network callback reports no unmetered network; a transfer under way when the phone leaves Wi-Fi stops and goes back to the front of the queue, and the notification and the Downloads page say "Waiting for Wi-Fi".
- **Asking:** the item menu (*Download*, *Cancel download*, *Remove download*, *Retry download*) and the item page's Download button, which shows a bar (a ring on a phone) while the file comes. A series or season queues each of its episodes the account may download. The Downloads page (account menu) lists them all, with their progress, size or error.
- **Playing:** `run_session` looks for a finished copy first (`downloads::find_local`), and when the version asked for is the one downloaded, it skips `PlaybackInfo` and plays the file (a `file://` URL, no auth header; Media3 reads it through a `DefaultDataSource`) with its stored media source, so the track mapping is the same as streaming it. Its external subtitles come from their files. It still reports to the server, as direct play with no play session. The downloaded copy's chapters and segments stand in for the server's when it can't be asked.
- **Watch state:** when a downloaded file's playback ends, its `item.json` takes the new resume point (watched past 90 %), so it resumes there offline, and the Downloads page's copy follows. A stop report the server didn't take waits in `pending.json`, only the latest per item (an earlier one, sent first, would make the later look older than the playback it recorded); the next online sign-in sends it (`downloads::flush_pending`), unless the server's `LastPlayedDate` for the item is newer, i.e. it was watched elsewhere since.
- **Spoiler protection** (`spoilers.rs`): the setting is kept in egui's context data, set at sign-in and from Settings, so the widgets that draw an item's picture (`image::show_item`, used by cards and `MediaRow`) and a season row's overview ask `spoilers::hides` without a parameter through every page. It covers unwatched episodes that haven't been started.
- **Offline mode:** an online sign-in saves the user and server info (`session.json`). At launch, when the server can't be reached and the account has downloads, the app signs in with that and the stored token, offline (`Services::offline`): no websocket, no transfers, no reports (each would wait out a timeout), and a shell with only the Downloads page, an *Offline* tag where the search box is, and no SyncPlay. Downloads draw their saved posters (`ImageCache::get_file`). The restore is tried again after 10 s, then backing off to a minute; once the server answers the screen is swapped for an online one, after any playback ends (`App::tick_reconnect`). A token the server no longer takes goes to sign-in.

## 6. App architecture

### State: one owner, no entities

- `App` (`app.rs`) is the `eframe::App`. It owns the screens (`Restoring`, `SignIn(Box<Login>)`, `SignedIn(Box<SignedIn>)`), the toasts, the window's `Placement`, the zoom, and the keys `raw_input_hook` took from egui for the app.
- While signed in, `SignedIn` holds the session's `Services` and the `Shell`. Pages get a `&mut PageCx` each frame: `ctx`, `services`, a `nav: Vec<NavRequest>` to push into, and `render_state` (the player's video needs the wgpu device; `None` in tests). There are no globals and no `Rc<RefCell<…>>`.
- `Services` (`services.rs`) is everything per signed-in session: the session (client, user, server), `user_data`, `events: Vec<AppEvent>`, `images`, `playback`, `syncplay`, `live`, `remote`, `cast`, `downloads`, the item page's playlist edit queue, Settings' queue of server-side saves (`config_saves`, so a change is saved though the page was left), and the marks and fetches that outlive a frame (a watched change, a series' next episode, a shuffle). `Services::new(session, ctx)` takes the `egui::Context`, which the services keep to wake the UI. `Services::tick(ctx)` runs each part's background work: images, the item menu's finished requests, playlist edits, the downloads', then playback's, the websocket's, remote control's, SyncPlay's and the cast's.
- Cross-service calls that would otherwise be globals are methods on `Services` (`control(UiCommand)`, `play(&item, options)`, `play_all_with`, `enqueue`, `reload`, `mark`, `play_up_next`); each part's module adds its own `impl Services` block, so `services.rs` stays small.
- `AppEvent`s are what the app or the shell must act on: `Toast`, `AppearanceChanged`, `SessionExpired`, `SignOut`, `SwitchAccount`, `AddAccount`, `PlaybackStarted`, `PlaybackEnded`, `ToggleFullscreen`, `LeavePlayer` (Back from the player while casting). The app drains them after the shell has drawn.
- Adding an account parks the signed-in screen in `App::parked`: it keeps ticking (playback, the websocket), its toasts still show, and its screen-changing events (`SessionExpired`, `SignOut`, `SwitchAccount`, `AddAccount`, `ToggleFullscreen`) are dropped, while anything else waits in its queue for the shell after *Back to your account*.
- Ending a session (sign-out, expiry, switching, removing the parked account) calls `Services::end()` (stops playback and a cast, leaves a SyncPlay group) and then drops the screen. Quitting saves the window placement and calls `Services::shut_down` on the signed-in session and a parked one (a cast is left playing), waiting up to 3 s.
- `user_data` counts changes to the user's watch data: bumped when a session ends, when the server says it changed elsewhere (coalesced, half a second later, and not during playback), and by the app's own edits.

### Pages and navigation

- A page is a struct implementing `views::Page`: `title()`, `scope()` (its key bindings), `on_key(action, cx) -> bool`, `on_text` (the library's letter jump), the search hooks (`set_search_term`, `enter_results`, `hide_cursor`), and `show(ui, cx)`.
- The shell keeps a stack of `Box<dyn Page>` and each page's `Route` next to it (`StackEntry`), so Settings' toggle and the results page are found by route rather than by downcasting. Pages stay alive while stacked, so Back keeps their state. The top one is drawn in a `CentralPanel` under the top bar; both panels are frameless over the backdrop's gradient (`backdrop::fill`), and a page scrolled under the bar marks its top edge with `backdrop::scroll_edge`'s hairline.
- `views::open(route, cx)` makes the page for a route. Pages navigate by pushing `NavRequest::Push(route)` / `Back` into `cx.nav`; the shell applies them after drawing and requests a repaint, so the new page shows at once.
- Loading (see `views/home.rs`): a page keeps a `Load<T>` (`widgets/text.rs`), an `Option<Task<…>>` and `loaded_at: Option<u64>`. `show` starts a load when `loaded_at != Some(services.user_data)` — the first load, Retry (`None`) and watch data changing elsewhere — then polls the task; what's on screen stays until new data arrives. A page under others doesn't reload in the background: it catches up when it's back on top. The item page's first load may already be running: `services.prefetch` (`views/item/prefetch.rs`) starts it once the pointer has rested on the item's card, and the page takes that `Task` over. Owners keep a generation counter (library pages, playback sessions) and drop results for an older one.
- While a page loads it shows the mascot (`widgets/mascot.rs`), the jellycat: every outline tessellated once with `lyon_tessellation` into an `egui::Mesh` and posed per frame (egui fills convex paths only, and these are concave).
- The sign-in form (`views/login.rs`) is one panel under the mascot (`mascot::watching`), which reacts to the form through a `Watch` filled in as the fields draw: it looks toward the focused field's caret (its eyes move, its mouth and cheeks half as far), shuts its eyes while a hidden password has the keyboard, and wears the confused face while an error shows. Its place is allocated before the panel and it's painted after, so it follows this frame's caret; it floats a little above the panel with no shadow. An address typed without a scheme is tried over HTTPS, then plain HTTP; a refused certificate stops there with its own error instead of falling back, and any other HTTPS failure (a port that only speaks HTTP) moves on. A server that answered only that fallback gets a step of its own before the credentials: a warning notice that the connection isn't encrypted, *Connect anyway* and *Back*, since whoever sits on the network can make HTTPS fail. An address typed with `http://` skips it, and a server reached over HTTP shows `http://` before its host in the panel's server line.
- **The look** is `docs/DESIGN.md`'s. Its colours are `theme::Tokens` (the backdrop's gradient and glow, `surface`, `inset`, `ink`, `brand`, the avatar pastels, the status colours), one set per theme; `theme::visuals` builds egui's colours from them, so egui's own widgets match, and the shell sits on the backdrop's gradient (`widgets/backdrop.rs`). Its pieces are shared widgets in `widgets/` (the panel, fields, buttons, rows, pills, popups, toasts, page states, …), each drawn in every state in both themes by the component gallery (`ui_tests/gallery.rs`); `docs/DESIGN.md` lists them. The form checks focus by the focused widget's id, since `Response::has_focus` is false while the window lacks the OS's focus.
- Scrolling (`smooth_scroll.rs`): egui already eases a wheel step over frames and leaves trackpad deltas alone; with the animations setting off, `App::raw_input_hook` splits a wheel step into the deltas egui applies at once. A shelf's arrows glide a page over (`smooth_scroll::Glide`) and its drag follows the pointer 1:1 and stops with it, taking no wheel.

- Settings (`views/settings.rs`) is a menu beside a scrolling column of every section. The menu has the sections in three groups, by where their settings are kept: *This device* (the config file: Appearance, Playback, Playback languages, Audio, Subtitles, Downloads, Storage, About), *Integrations* (optional server plugins, asked of the server: Subtitle sync and Intro Skipper, each with the device preferences that change what it does) and *Jellyfin server* (the signed-in user's `UserConfiguration`, which the web client and other apps share: Account, Languages, Home). A section is its title with a tag naming its store and one card of rows split by hairlines: each row's label over its description at the left, its control at the right, and the key it saves in the label's tooltip. A device setting off its default has an undo button left of its control, which leaves the key out of the file again (the server's have none: the app has no default of its own for them). The first section of each store has a line saying what keeping them there means (the server's names the user and server, and says while a save is out). A menu entry clears the search and scrolls its section's start to the top (`ui.scroll_to_rect`, eased like any scroll), with room left under the last section for it to get there too; the menu marks the section at the top of the column, or the one an entry asked for until the scroll arrives (at most a second). The search is the top bar's box, which filters the page while it's on top (`Page::own_search`, *Search settings*) instead of opening the results page, and gives back the results' term when Settings goes: it filters every row by its store, section, label, description and key, and shows the sections with matches, their match counts in the menu; Esc in the box clears it. The rows are `Row` consts listed in `ROWS`, which the search reads, so a new row goes in both. Each section is a surface in the column, its title on the backdrop, flags are `widgets::toggle::switch`es and the account is an `AvatarRow` (`docs/DESIGN.md`).

- The server's sections read `/Users/Me` and `/Localization/Cultures` when the page opens. A change shows at once and is saved by `Client::update_user_configuration`, which reads the whole configuration, changes only the given fields and posts it back (`POST /Users/Configuration`, 10.9+: the server replaces it wholesale, so fields the client doesn't model must survive). One save is out at a time, later changes merged behind it; a failed save toasts and reloads what the server has. *Leave watched items out of Latest* bumps `user_data` once saved, so Home reloads.
- The Integrations sections check the server when one of them comes on screen, and again from their own refresh button: LAPSE's access at `/Lapse/Access` and, for Intro Skipper, the server's plugins at `/Plugins` (`Client::installed_plugins`). A 403 from the administrator-only plugins endpoint is a state of its own (*Admin check required*), not a failure; an expired token still ends the session as everywhere else.

### Top bar

- The bar is the app icon, Back while there's a page to go back to, the top page's title, the search box in the middle, and on the right SyncPlay (its panel), Settings (opens Settings, or closes it when it's on top) and the account menu. The buttons are `widgets::round_button::RoundButton`s: a muted icon with no frame, an `inset_hover` circle under the pointer, and SyncPlay on (circle kept, icon in `brand`) while in a group; the account button is the user's avatar (`avatar::paint`). The search box is always open: sign-in's field (`base` text, 12 × 9 margin, `inset` fill) with the search icon inside its left end. Its width shrinks with the bar (at least 120 px) so the icon, Back and a title fit on its left and the buttons on its right at any window size or zoom. While the field has text, a round clear (×) button at its right end (`field::trailing_button`) clears the text, closes the results as clearing by keyboard does, and keeps the keyboard in the box; it skips focus (`Focus::Skip`) and has an AccessKit name, so Tab still belongs to the field.
- **On a phone** (`layout::Size::Compact`: touch, and under 600 points wide) the bar is 56 tall: Back (or the app's icon at 32 on Home), the title at `lg`, and Search, SyncPlay and the account at the right; Settings is an entry of the account menu. Search opens the results with the keyboard in the box (over Settings, the box filters Settings instead); over the results, and over Settings while its box has the keyboard or a term, the search box takes the title's place and the buttons'. A bottom bar (`Shell::bottom_bar`) has the places to go, Home and Libraries (`views/libraries.rs`, the user's libraries as tiles): a place's page goes right above Home, closing what was there, the open place is the one just above Home (a library opened from Libraries is still under Libraries), and its button again goes back to its first page. Home leaves out *My Media*, and Settings is a list of its sections, each opening on a page of its own (`Route::SettingsSection`). On a phone the results stay open with the box emptied. The bottom bar goes while the soft keyboard is up, and slides away while the page scrolls down (`BottomBar`, fed by `layout::note_page_scroll` from `backdrop::scroll_edge`). Medium (600 to 840, a phone in landscape) and expanded keep the desktop's bar; without touch the layout is always expanded, so a narrow desktop window doesn't change.
- **Search:** the box is the bar's only text field. Typing opens the results page (or comes back to it from a page opened from it); clearing the box closes them; Enter or Down moves into them; Up or Shift+Tab the results leave unused at their first row go back into the box. Esc gives the keyboard back to the page (over the results it closes them and clears the box).
- **Casting:** once a Chromecast has been found (or while casting) a cast button sits just left of SyncPlay: `cast`, or a lit `cast_connected` while casting, and off with its reason in a SyncPlay group. Its panel (`views/casting.rs`, built like SyncPlay's) is *Cast to a TV* with a *Casting* dot while casting, the TVs under *On this network* as one `list_row::block` of rows (a TV icon or `speaker_group`, the name, the model or *Group*; the one in use lit, with a `brand` `cast_connected` and *Casting*), and while casting a now-playing card above them (thumbnail, name, progress, play/pause, the 10 s skips and the TV's volume; a click or Enter opens the controller) and *Stop casting* under them with the link *Disconnect, and leave it playing*. While casting the player page is a controller (`views/player/controller.rs`) in the app's theme: on the desktop one column (the backdrop as a card, the name, the seek bar, a big transport, the TV's volume and chips that open the player's track, chapter and version menus, with the TV's pill and *Stop casting* at the top); on a phone the backdrop across the top over a sheet with the same controls and full-width track rows. Back leaves it and the cast goes on; the now-casting bar (at most 640 × 68, 24 up from the bottom, radius 18; on a phone full width less 8, 64 tall, above the bottom bar) brings it back, and the shell keeps room under the page for it.
- The SyncPlay panel hangs under its button in the menus' frame, placement and opening motion (`popup::panel`), 340 wide with 16 points of room, and is laid out like a small surface. Without a group: a *Watch together* heading, the server's groups as `AvatarRow`s (their members' avatars overlapping, the name, who's in it and the state, a `brand` *Join* at the right end; the whole row joins), then *New group*, which is `quiet` beside those rows and `brand` when there are none (the groups icon over "No one is watching together right now."). In one: the group's name with its state as a coloured dot (green playing, amber waiting, grey paused or idle), *Watching* with each member as an `avatar_row::person` (the user's marked "you"), then the queue in one inset block (the playing entry marked ▶ in `brand`, the others numbered, round shuffle and repeat toggles beside its label, and round move and remove buttons only on the row the keyboard or pointer is on) and *Leave group* as a `button::quiet_danger`. Everything in it is clicks only (`Focus::Skip`): the panel reads its own keys, and the keyboard's place is a ring (on a toggle or button) or the row's highlight. The account menu is a `PopupMenu` (`widgets/popup.rs`): the saved accounts with their server in muted text and the current one checked, then *Add account…* and *Sign out*.

### Async

- **The rule:** UI code never awaits `jellyfin` futures. Work runs on the tokio runtime (`runtime.rs`), and the UI polls for it.
- `Task<T>`: `Task::spawn(ctx, future)` runs the future on tokio and requests a repaint once its result is ready. `task.poll()` hands the result over once; a panic in the future is raised again on the UI thread. Dropping the task aborts the future. Owners keep `Option<Task<T>>`: replacing it cancels the previous one, and they set it back to `None` after `poll` returned the result.
- Long-lived streams (a playback session's updates, the websocket) are a `task::channel`: `Sender::send` requests a repaint after each send, `Receiver::drain` takes everything without waiting. `Services::tick` drains them.
- Timers (controls hiding, the search debounce, SyncPlay's drift checks, saving the window placement, reconnects) are a `task::Deadline`: `set(after)` starts or restarts it, `cancel()` stops it, `fire(ctx)` returns true once when it's due and otherwise asks for a repaint for the remaining time. No thread sleeps on the UI side. A deadline is only as punctual as the frames, so what must happen at an exact time (SyncPlay's scheduled commands) waits on tokio instead.
- `Services::tick` runs from `App::logic`, which eframe also calls while the window is hidden whenever a repaint was requested, so playback and the sign-in form's requests carry on while the window is minimised.
- Idle CPU stays near zero: nothing requests a repaint every frame except while something moves (video, an animation, a loader). An animation (`motion.rs`) asks for frames only while it runs: once a page's entry is over, a repaint for a hover or a key draws it at its end state and asks for no more. A loader is one of the moving things: it asks for a frame every 33 ms for as long as it's on screen (the spinner while a page loads or a season's episodes load, the player's loader, the restoring screen). The confused mascot over an empty state moves the same way, for as long as the page is up.

### Keyboard

- **egui or the app, per frame.** egui moves focus by itself (Tab from nothing; the arrows once a widget has focus) and presses the focused widget with Space or Enter. On a cursor page that would fight the cursor, so `App::raw_input_hook` decides before egui sees the frame's input, from the state the last frame left:
  - **egui keeps every key** while it's busy with keys (`keys::egui_wants_keys`): a widget has focus (a text field, or anything reached with Tab on a page without a scope), or a modal, menu, combo box or popup is open. egui then works as egui does, and the code that owns such a widget reads the keys it needs itself (`consume_key`).
  - **Otherwise the app takes the keys bound in the active scopes** (`keys::take`): their press events are removed from egui's input, queued, and routed by the shell before anything is drawn. Unbound keys and all releases stay with egui.
- `keys.rs` has one table, `BINDINGS`: `(Scope, modifiers, key) → Action`. The scopes are `App` (the zoom, on every screen, sign-in included), `Shell` (Back on Esc, Backspace and Alt+Left; search on Ctrl/Cmd+F), `Browse` (arrows, Tab, Shift+Tab, Enter; the item page's rows add W, Alt+Up, Alt+Down and Delete) and `Player`. The active scopes are the top page's `Page::scope()`, `Shell` and `App`. Modifiers match exactly, except on punctuation, which some layouts type with Shift or AltGr.
- A page without the cursor (Settings) returns `None` from `scope()`: Tab, arrows, Space and Enter stay with egui there, while Esc and Backspace still go back when nothing has focus.
- Routing order: open dialog, menu or focused text field (through egui) → the top bar while it has the keyboard → the page (`Page::on_key`) → the shell's own keys (Back, search). Up past a page's first row moves into the top bar; Left and Right move along it, Enter presses, Down or Esc goes back to the page with its cursor where it was.
- The browsing `Cursor` (`browse.rs`) is pure logic with unit tests. A page implements `browse::Browse` (`cursor`, `sections`, `activate`, `adjust`, `at_edge`) and makes `browse::on_key` its `Page::on_key`. While drawing it asks `cursor.take_reveal()` once for the move and scrolls the selected card into view itself (`scroll_to_me`, or its own scroll offset where the row isn't drawn, as with `ScrollArea::show_rows`), and calls `browse::hide_on_click`. The cursor stays hidden until a key is pressed and hides again on a click.
- Menus: every list of choices that pops up is a `widgets::popup::PopupMenu` — the item menu (a card's right-click), the item page's *More* and version menus, the account menu and the player's version menu. It is opened with `PopupMenu::open`/`toggle` (saying whether the keyboard or the pointer opened it) and drawn each frame with `show`, which returns the index picked; whether it's open is egui's popup memory, and its highlight is kept under its id, so pages hold no menu state. The pointer and the keyboard share one highlight, a filled `accent` row (a menu opened from the keyboard starts on its checked row, or its first; a list taller than its panel or sheet opens scrolled to its checked row). A menu of more than twelve rows (the Settings languages) has a filter field pinned over them that narrows them by name; it has the keyboard as the menu opens (with touch, a tap brings up the soft keyboard), so Backspace, Space, Home, End and Left/Right edit it rather than act on the menu, Enter picks the highlighted match (the first, after each change), and the keyboard goes back to the select once the menu closes: Up/Down wrap, Home/End, Enter or Space pick, Esc, Backspace, Alt+Left or a click outside close, Ctrl/Cmd+F closes and reports `search`, and Tab and Left/Right stay in the menu. It reads those keys while it draws (`keys::take_exact`, so Alt+Up/Down stay the page's) and cancels egui's queued focus move, which egui only applies at the end of the pass, so the keys can't reach a button behind it. Rows are painted, non-focusable and tell AccessKit their role (`MenuItem`, `MenuItemRadio` for a checked choice, `MenuItemCheckBox` for Watched and Favorite). Lists of choices that aren't menus draw the same rows with `popup::row` and move their highlight with `popup::step`, so they look and walk like one: the genres, tags and ratings dialog (`Entry::ticked`, any number at once) and the player's track lists; there the roles are `Button`, `RadioButton` and `CheckBox`, and the pointer takes the highlight as it does in a menu. *Add to playlist*'s playlists walk the same way (`popup::step`) but are inset rows on the dialog's surface, each a `Button` named with its entry count ("Road trip, 14 items"), the focus ring on the highlighted one while the keyboard moved it there. The SyncPlay panel and the player's settings and chapters menus aren't lists of rows and draw their own popups, reading their keys the same way. Selects are `widgets::select`: a painted box (a `ComboBox` to AccessKit, its value the chosen name) whose list is a `PopupMenu` with the chosen row checked — the library toolbar's, the Settings pickers and the item page's and player's version pickers. On pages with a cursor the box takes no focus (the page's keys step it); in Settings it takes egui's focus, Enter or Space opens its list on the chosen row, and Left/Right still step it.
- In the player: Space pauses, ←/→ seek (10 s, or the setting's 5, 15 or 30), ↑/↓ change the volume, M mutes, Shift+N / Shift+P play the next / previous episode (or movie of its collection), PgUp/PgDn go to the previous/next chapter, Enter or S skips the intro (or plays the next episode from the up-next card, or starts over after an automatic resume), [ and ] change the speed, Z and X the subtitle delay, Q opens the queue panel, I shows the playback info, A cycles the aspect (fit, fill, stretch, 16:9, 4:3), . and , step a frame while paused, L sets an A–B loop's start, then its end, then clears it (neither in a SyncPlay group), F toggles fullscreen, and Esc closes the queue panel, then leaves fullscreen, then dismisses the up-next card, then leaves the player.

### Theme and appearance

- `theme.rs` applies the config's theme (dark, light, or the system's), text size (90–150 % of egui's text styles, or the desktop's: the Windows registry, GNOME's `gsettings`, KDE's `kdeglobals`, read again when the window regains the focus), zoom (Ctrl/Cmd `=`, `-`, `0`, saved as `ui_zoom`), and animations (`animation_time` 0 and no scroll animation when off). `theme::animations` is how `motion.rs` and the shelf glide read the setting.
- `motion.rs` has the times and curves for what appears: a page rises and fades in, Home's shelves come in one after another, a loaded image fades in over its blurhash, the Watched and Favorite icons pop, and the player's prompt slides in while its bars fade in. A series' season band has its own `motion::unfold`: its height eases open (so the shelves below slide down rather than jump) while its content slides out from under the seasons and fades in, its episode rows come in one line after another as they arrive, the height follows the band's content afterwards (the loader giving way to rows, another season opening in its place), and closing the season folds it away. Enter's reveal keeps scrolling to the band until it has stopped growing. An animation plays when what it wraps appears (egui memory keyed by pass adjacency, so a frame's several passes count as one appearance); with the setting off everything is drawn at its end state at once.
- On Linux the desktop's colour scheme comes from the XDG portal (`theme::SystemTheme`), read on tokio; Windows and macOS let egui/winit follow the system.
- Colours come from egui's style. The player stays dark over the video in both themes and takes its colours from `theme::over_video` (`Color32` constants): the bars' scrims, the sliders' track and thumb, chapter marks and the cards. Its menus sit on an opaque surface in neutral greys (`over_video::MENU`, `MENU_BORDER`, `MENU_INK`, `MENU_INSET`, `MENU_INSET_HOVER`, `TAB_TRACK`), its one accent is the dark theme's `brand` (`over_video::BRAND`). Its widgets are painted by the page rather than built from egui's, so each registers its own AccessKit info (`Response::widget_info`: a button's name, a tab's or row's selected state, a slider's value) while staying non-focusable — egui focus would take every key from the player, so they are clicked, never tabbed to.
- Settings raises `AppEvent::AppearanceChanged` after saving an appearance setting; the app calls `theme::apply` (the appearance is the app's, so it applies on the sign-in screen too).

### Languages

- Every text the interface shows is a Fluent message in `crates/app/i18n/<language>/tabbyfin.ftl`: English (`en`, the fallback) European Portuguese (`pt-PT`) and Spain's Spanish (`es`), embedded in the binary through `rust-embed`. Code asks for one with `i18n::tr!("message-id", name = value)`, which wraps `i18n_embed_fl::fl!`: a missing id or argument fails the build against the English file, and `i18n::tests` fails when a translation lacks a message, has a stale one or names other arguments. Logs, panics, config keys and the server's own text (titles, names) aren't messages.
- The language follows the system's preferred languages (`sys-locale`; any Portuguese gets pt-PT, any Spanish es, anything else without a translation English) unless *Settings → Appearance → Language* picks one (`config.language`). `i18n::apply` runs with the appearance, at launch and on `AppEvent::AppearanceChanged`; egui draws each frame anew, so the change shows at once, except in text kept from before (a toast already up).
- The loader is a process-wide `LazyLock`, the app's one global: messages are made on the UI thread and on tokio's. Fluent's bidi isolation marks are off, since the fonts draw them as boxes. Tests always run in English.
- Counts use Fluent's plural selectors, and a sentence is one message with arguments, never pieces put together, since word order differs between languages.
- Numbers the interface writes go through `i18n::decimal` for the fraction's mark and `i18n::grouped` for thousands: English's `4.3` and `1,284`, Portugal's and Spain's `4,3` and `12 840`. Both group from five digits, with a no-break space between them, since the fonts have no U+202F.
- A page's title is made each frame with `tr!` (`Page::title` returns a `String`), so a change of language reaches the top bar on the next frame; a page named after the server's data hands back a clone.

### Desktop integration

While a video plays, `desktop::Desktop` (owned by `App`, updated every frame from `App::logic` with the signed-in services) does four things, all from `NowPlaying`; none of it exists on Android, which keeps its own screen on. Casting leaves `NowPlaying` empty, so nothing is registered then.

- **The display stays awake** while the video isn't paused (`Awake`, which acts only on transitions): `SetThreadExecutionState` on Windows (on the UI thread, which owns the request), the XDG portal's `Inhibit` with `org.freedesktop.ScreenSaver` as the fallback on Linux (over `zbus` on the runtime, ending with its connection), an IOKit `PreventUserIdleDisplaySleep` assertion on macOS. Pausing, stopping and quitting release it.
- **The system's media controls**, registered when playback starts and dropped when it ends: Windows' media overlay and macOS' Now Playing through `souvlaki` (`desktop/media_controls.rs`; the overlay is attached to the window's HWND), MPRIS served by our own `zbus` code on Linux (`desktop/linux/mpris.rs`: `souvlaki`'s MPRIS backend runs its own non-tokio thread, which the app's `zbus` can't serve from). `Reporter` turns `NowPlaying` (a `Snapshot`: title, series and season of an episode, duration, artwork, state, position) into the few reports the OS needs; commands come back as `Command`s on a channel (the OS's threads wake the UI) and run through `Services::control`, `play_next` and `play_previous`, so a SyncPlay group gets them. The position moves on at the playback speed, as the player's seek bar does, and the state carries that rate: `Reporter` expects the position at it (so 2× isn't a jump to report again) and tells a change of speed, and MPRIS reports it as `Rate` (`MinimumRate` and `MaximumRate` are the menu's speeds) and extrapolates `Position` with it, so no `Seeked` fires at 2×; Windows' and macOS' controls take no rate. An OS seek without an amount uses *Settings → Playback*'s seek step. The artwork is the item's image URL, which has no credential (the token is a header), and `artwork_url` strips one if it ever has.
- **The window's title** names what plays (an episode as *Series · S1:E2 · Name – Tabbyfin*) and goes back to *Tabbyfin* after.
- **The taskbar button** (Windows, `ITaskbarList3`) shows the position, in the paused colour while paused, cleared when playback ends.

### Window placement

`window.rs` saves the window's bounds half a second after a move or resize and reopens it there. Eframe lists no displays before the window opens and afterwards names only the monitor the window is on, as a size without a position, so the question is settled before the window exists, where the OS can be asked: on Windows the process is made DPI-aware first (winit would only do it when its event loop starts, and until then Windows reports monitors scaled to 96 DPI), then the saved rectangle's centre is looked up among the monitors (`EnumDisplayMonitors`), and a spot on none of them opens the window centred on the primary. Everywhere else the window manager (or AppKit) keeps a window on screen, and Wayland doesn't let an app place its window at all, so the saved spot is used as saved and the app neither guesses nor moves the window after it's up. The placement is stored as physical pixels for the frame's top-left plus the scale factor they were measured at, with the content size in OS points — what eframe's own window storage keeps — so the UI zoom and a monitor of another scale both reopen right. On Windows winit converts the launch position with the scale factor of the monitor the window is created on, so when the window doesn't open on its saved spot (a mixed-DPI setup) the physical position is set again after the first frame, and a maximized window maximized again after that; otherwise nothing is sent. Configs from before the scale factor (`window_bounds` without `scale`) keep their position in points and are saved anew on the next move.

### Update check

`update.rs` asks GitHub's latest-release API on launch, at most once a day (`update_checked_at` in the config), and a newer tag becomes a toast whose action opens the release page. A failed check is only logged and counts as no check, so the next launch tries again. *Settings → About*'s *Tell me when a new version is out* (`check_for_updates`) turns it off, and Android never checks, since the store updates the app. Debug builds take `TABBYFIN_UPDATE_URL` instead of GitHub's URL and check on every launch.

### Toasts

`toasts.rs` draws info, success and error notices in the window's bottom-right corner: 5 s (errors 8 s), longer while the pointer is on them, at most four at once, with a close button and optionally one action (`ToastAction::OpenUrl` for the update notice). The app owns `Toasts` and draws them over everything, on every screen; signed-in code raises them through `services.toast(…)`, and API errors through `services.handle_error`. Each toast is logged.

### Images and video

- `ImageCache` (`images.rs`) keeps the disk cache, a queue with a budget and blurhash placeholders, and hands out `egui::TextureHandle`s: `get(&ImageRequest)` queues a miss and asks for a frame, `Services::tick` uploads what finished. Every request carries a size (`ImageRequest::fill_width`, twice the drawn width), so the download stays small and the cache key covers it. Images bigger than the device's largest texture are scaled down as they're decoded. Loads stop with their owner (the load task selects on the completion channel closing). Blurhash previews are their own textures, with an LRU capped by bytes and entries. Trickplay (`trickplay.rs`) is a plain `Trickplay` the player page owns: `thumbnail(position)` and a `poll()` each frame, keeping the two most recently used sheets' tiles.
- **Video** is `widgets::video::Video`, one per playback session. It keeps the session's frame receiver, wakes the UI for each new frame, reports the drawn size to the player (`set_target_size`, so mpv renders at the size drawn, never above the video's), uploads the newest frame and draws it letterboxed on black. Software frames are RGBA written with `queue.write_texture` into one `Rgba8Unorm` texture per size, registered once with `register_native_texture` (a new size swaps the texture under the same id). GPU frames are the player's own textures, imported once per image of its ring and registered with egui-wgpu (`docs/in-app-video.md`). Dropping the widget frees its registration and stops the wake task.
- `widgets::video::import(render_state)` is what the app tells the player it can draw when a session starts it (`PlaybackManager::set_video_import` at sign-in): Vulkan memory on wgpu's Vulkan, D3D11 textures on a hardware DX12 adapter, pixels otherwise. A failed import falls back to software frames at the same position and stays there for the rest of the sign-in (`Services::fall_back_to_pixels`).

---

## 7. Dev environment

**Tools and tasks:** `mise install` installs the pinned Rust toolchain (with clippy, rustfmt and the two Android targets), Python and `gh`, `cargo-deb` on Linux, and for the Android build `cargo-ndk`, Gradle and a Temurin JDK 21 (the SDK and NDK come from `ANDROID_HOME`, `docs/android.md`). `mise tasks` lists the shortcuts: `run`, `ci`, `smoke`, `dev:setup`, `package`, and so on. The rest comes from the OS:

**Windows (current machine):**
- Rust on the MSVC toolchain, which needs Visual Studio 2022's *Desktop development with C++* workload (`winget install Microsoft.VisualStudio.2022.BuildTools --override "--add Microsoft.VisualStudio.Workload.VCTools"`). Build from the *x64 Native Tools Command Prompt*, or from a shell whose `PATH` doesn't put another `link.exe` first: Git for Windows (`usr\bin`) and coreutils both ship one, and the build then fails at link time with `link: extra operand`.
- Git for Windows, for the bash scripts under `dev/` and `packaging/`: mise runs its tasks through cmd.exe, so a task that needs a shell calls `bash <script>`.
- Docker Desktop, for the dev server, and ffmpeg for the test media.
- Python comes with mise (`python`, never `python3`: on Windows that's a Microsoft Store stub).
- libmpv and ANGLE are loaded from next to the exe: `mise run run` fetches both into `target/debug` and `target/release` before building (`mise run dev:assets` on its own, `packaging/fetch-libmpv.sh`, `packaging/fetch-angle.sh`, pinned in `packaging/mpv.lock` and `angle.lock`). A file that's already there is left alone, so delete `libEGL.dll` there to try the WGL path instead of ANGLE. The downloads are cached per machine (`packaging/download.sh`), so a new worktree fills its `target/` without fetching them again.
- `TABBYFIN_VIDEO=software` forces software video and `=gpu` forces the GPU path, even on software rendering, to compare the two.
- `TABBYFIN_ROUTE=play:<id>:::<media source id>` plays a specific version, e.g. the 4K HEVC 10-bit one that `dev/make-media.sh` adds to Test Movie.
- `TABBYFIN_CONFIG_DIR=C:\Temp\jelly-dev\config` gives test runs their own config folder, so your real sign-in isn't touched; an empty string uses the normal one.
- `TABBYFIN_KEYS="down right enter wait escape"` (debug builds) presses keys inside the app 3 s after launch, on any screen, 250 ms apart; `wait` pauses for a second. Together with a screen capture of the window (Snipping Tool, or PowerShell reading the screen), it tests keyboard navigation without touching the desktop's real keyboard or mouse.

**Linux:**
```sh
sudo apt install build-essential pkg-config libmpv2 \
  libvulkan1 mesa-vulkan-drivers vulkan-tools \
  libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 \
  libx11-6 libx11-xcb1 libxcursor1 libxi6
```
- `libmpv2` is the runtime library the player loads, and `libvulkan1` the loader wgpu renders through; neither needs a `-dev` package, because both are loaded at runtime.
- winit loads xkbcommon, the Wayland client and cursor libraries and the X11 libraries at runtime too, so building needs no `-dev` packages for them. The `.deb` names them as dependencies (`crates/app/Cargo.toml`).
- `cargo-deb` builds the `.deb` (it's in `mise.toml` for Linux only).
- Under WSL the app runs through WSLg (`WAYLAND_DISPLAY=wayland-0` is set) and needs a working Vulkan driver, such as mesa `dzn` or llvmpipe; run `vulkaninfo --summary` before debugging rendering problems. Linux video falls back to software there, so daily UI work is better done with the native Windows build.

**Test server:** see `dev/README.md`. It's a Jellyfin 12.2 container with a synthetic library generated by ffmpeg, set up by a script.
- A second container runs Jellyfin 10.11, the minimum version, on port 8097: `mise run dev:min` sets it up and runs the smoke test against it.
