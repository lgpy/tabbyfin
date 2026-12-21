# Rune desktop + shared Rust core + Kotlin Android/TV port

Execution plan for the active full-port goal. This is a living checklist: record evidence and update it as slices land. Do not mark a gate complete from source inspection alone.

## Status

- **Base:** `78ea3fcbe75002f044a1a456305558c0b0d31319` (local `main` when the port started). The port branch was fast-forwarded from the older `512e3a09` research base before implementation.
- **Current phase:** **0 — feasibility spikes**, with **phase 1 core extraction started** in a small independent slice.
- **Production implementation:** `local_queue`, shuffle, track-language domain logic, shared audio/engine data types, the process-long Tokio runtime, structured errors, and atomic request slots now live in `tabbyfin-core`; `player` and egui retain their existing call paths through re-exports/adapters. Windows ANGLE now emits the empirically verified BGRA8 format shared by Rune and egui. Other spike work remains isolated in its own worktrees.
- **Research:** Tabbyfin originally inspected at `512e3a09`; Rune inspected at `e11cb372b9c51fd4b1597d4051a27e47ce9ac736`. The current-base core interface report is `C:/Users/lgpy/AppData/Local/Temp/tabbyfin-port-planning/core-interface-78ea3fcb.md`; its line references predate the queue extraction and must be re-checked before editing those files.

## Non-negotiables

1. Preserve current behavior per target; no silently dropped feature. A beta may defer named features only with explicit approval, but must not replace the current app.
2. Keep the current egui desktop and Android apps buildable and releasable until their replacements pass parity and rollback checks.
3. Preserve user data without a one-time migration: `config.toml`, `accounts.toml`, device ID, credential account keys/service names, download indexes/metadata, and `.part` resume state must remain compatible.
4. Keep the Jellyfin 10.11 minimum and current 12.x behavior, including authentication/origin checks and the session websocket.
5. Preserve the loopback `StreamProxy`: player stream requests must not leak the server token to another origin or put it in a player-visible URL.
6. Preserve newer base behavior, including desktop/Android PiP, AV1 transcode selection, the standalone gallery, current Android volume/PiP fixes, and current UI-test coverage.
7. Core modules return structured errors and message IDs/arguments, not prelocalized strings or tokens. Bridge models use explicit units and legal-state enums.
8. Video frames and decoded image bitmaps do not cross the Kotlin FFI. Playback/download/SyncPlay work continues without a UI frame or event subscriber.
9. No global tool installation, Docker dev tasks, project-named Android AVDs, or emulator use during a large build. Use the existing kiri Jellyfin server and shared `pixel` AVD; real hardware gates remain explicit.
10. Do not claim unrun checks passed. macOS, real Linux/NVIDIA/Intel GPUs, physical phones, Google TV, casting hardware, and signing/notarization require real environments or an explicit user waiver before the goal can be complete.
11. Fencing a stale response is not enough: stale work must not mutate core state. A newer request for the same logical slot supersedes older work, and each mutation is generation-checked at commit.

## Target architecture

```text
Rune desktop shell --\
                      >-- tabbyfin-core --+--> jellyfin / cast
Kotlin phone/TV -----/                    +--> PlaybackEngine port
                                          +--> Platform port
```

- Shells depend on `tabbyfin-core`; core depends on neither Rune nor a player implementation.
- Desktop injects libmpv. Kotlin injects Media3/mpv through the same semantic playback interface.
- Platform adapters own credential stores, paths, network callbacks, multicast locks, foreground downloads, and OS integration.
- Core owns accounts/session/domain state and long-lived Tokio work. Shells own navigation, focus, scroll, dialogs, text editing, and animation. Rune browse/player/TV surfaces use app-owned cursors without focusable grid elements; native focus is reserved for modals and cleared explicitly on surface changes.
- Narrow feature interfaces replace the exported `Services` god-object. Requests carry IDs/cancellation; core-side, slot-scoped generations fence both stale replies and stale state mutations at commit.
- Video goes libmpv → Rune on desktop and Media3/mpv → `SurfaceView`/`PlayerView` on Android, bypassing core events/FFI.
- Images share URL/auth/disk-cache policy; Rune and Coil own decoding and memory budgets.
- The proven Android bridge direction is UniFFI exactly pinned to 0.33.0 with JNA's Android `@aar`, AGP 9 built-in Kotlin, and bindings regenerated whenever Rust metadata changes (UniFFI's checksum gate catches stale bindings). Generated Kotlin renames `*Error` to `*Exception`.

### Disposition

| Area | Disposition |
|---|---|
| `crates/jellyfin`, `crates/cast` | Keep, including `StreamProxy`, fixtures, fake-device tests, and server integration coverage. |
| Pure queue/track/marker/item-menu helpers | Extract mostly unchanged. |
| Config/accounts/session/download persistence | Extract with paths and credential stores injected; preserve formats. |
| Playback/downloads/SyncPlay/live/remote/cast controllers | Extract from egui `Services` in vertical slices; replace frame-polled tasks with core events. |
| Desktop libmpv host/wire/producers | Retain as engine, adapting video negotiation/producers. Do not export raw mpv commands as the shared interface. |
| Android Media3/JNI/GameActivity/IME/surface glue | Replace with Kotlin adapters after parity; remove only in final cleanup. |
| Views/widgets/theme/motion/navigation/input | Rewrite per shell using current design tokens/assets and pure logic. |
| Desktop OS integration | Keep souvlaki/zbus where Rune lacks SMTC/MPRIS/Now Playing; adopt Rune equivalents only after behavior checks. |
| Localization | Keep Fluent as source initially; core returns message IDs/args and Kotlin resources are generated. `rune-i18n` JSON/ICU migration is separate. |

## Phase gates

### 0. Feasibility spikes — in progress

- [x] Pin a full Rune rev (`e11cb372b9c51fd4b1597d4051a27e47ce9ac736`); the downstream UI spike built and tested on Tabbyfin's Rust 1.99.0, so the 1.99.1 pin caused no blocker and no toolchain install was needed.
- [ ] Rune headless test and PNG snapshot on all available desktop CI targets. Windows now passes 7/7 behavior tests, 4/4 focus-routing tests, and four inspected headless PNG scenes. The earlier snapshot "hang" was the spike omitting Rune's `tooling` feature, which made `--snap` silently run windowed; downstream snapshot crates must enable `tooling`/`devtools`. Other desktop targets remain unrun.
- [x] Cozy light/dark widget and browse-cursor probe: arrows/column, Tab section, Enter, Escape, pointer/keyboard mode pass headlessly. Measured routing: arrows reach the app while nothing is focused, Tab is dual-delivered, and a focused element captures arrows/Enter/Escape first. **Decision:** app-owned cursors with no focusable grid elements for browse/player/TV; native focus reserved for modals, with explicit blur on surface changes; Tab section-switching stays app-level.
- [x] Custom font/icon feasibility recorded: Material Symbols PUA glyphs and ligatures render; every named family must be registered because non-empty `AppSpec::fonts` disables embedded Inter. Inter covers PUA U+E02C–E04A including play_arrow U+E037, so icon runs need the icon family first or non-colliding codepoints.
- [x] Blurhash/image-placeholder rendering on Windows: Rune has no blurhash support at the pinned rev, so the probe uses cached `blurhash 0.2.3` plus `image 0.25.10` (PNG only), fully offline. Offline resolution/check passed in 49.7 s; 2/2 tests pass, including upstream encode/decode vectors and a byte-exact `Pixels::from_rgba` → `to_rgba` round-trip. The headless `--snap` run self-exited without a window; after the parent-found caption clipping was fixed and both checks rerun, the final 73,492-byte PNG was visually verified with correct letterboxing and the full unclipped caption `LNAdAqj[00aymkj[TKay9}ay-Sj[ — 256x256`. Report/logs: `C:/Users/lgpy/.vibe/worktrees/tabbyfin-b5accc2c29f2/rune-ui-video-spike/spikes/rune-blurhash/REPORT.md` and `target/rune-spike/logs/blurhash-check{1,2-rerun,3-rerun}.log`. `ImageCache::fetch_keyed`, windowed capture, release performance, and macOS/Linux remain unrun.
- [x] Windows libmpv software frames → `NativeSurface::push_bytes` → `El::native_surface`: correct color/orientation verified in dumps and window captures; scripted pause/seek/resize passed. Debug 720p push averaged 1.37–1.40 ms at ~17 fps; interactive key handlers and CPU% remain unrun.
- [x] Windows shared-frame transport feasibility: WGL/BGRA8 named handles imported and drew real frames with correct colors (`Pixels=0 Shared=196`, draws 135/135 and 158/158, no error; push avg 0.04–0.13 ms). ANGLE/RGBA8 was empirically rejected at draw time (`draws 0/0`, BGRA8 mismatch); the integrated BGRA8 producer then passed Rune draws and direct `d3d11va` hardware-decode checks, with legacy egui ANGLE/WGL regressions green (details below). Release CPU/pacing, 4K HEVC, other GPUs, and other desktop targets remain open.
- [x] Linux producer plan documented: current Vulkan opaque fd → Rune dmabuf planes, explicit DRM modifiers, same-device negotiation, and sync fences. Real GPU verification remains unrun until a Linux GPU environment exists.
- [x] Public/API stability audit completed at pinned `e11cb372` (report: `C:/Users/lgpy/AppData/Local/Temp/tabbyfin-port-planning/rune-api-stability-e11cb372.md`). Of 35 load-bearing items, 31 are public/documented, two are public but feature-trap-gated, and two are public methods reached through doc-hidden module paths; no load-bearing call requires doc-hidden/internal APIs. Keep the full-rev pin and gate every re-pin on the spike suites plus CHANGELOG review. Production wrappers must centralize feature selection, cross-platform frame/format negotiation, font registration, focus/key policy, and explicit pre-quit cleanup. Linux dmabuf, macOS IOSurface, windowed wake, `ImageCache::fetch_keyed`, and snapshots with the exact production feature set remain unrun; the external-blurhash `Pixels` placeholder path is now proven separately above. Parent verified main's `angle.rs` is byte-identical to the tested BGRA8 copy and raw logs show Shared=233, draws 233/233, `last_error=None`, and `d3d11va`; this supersedes the audit's stale open-ANGLE note.
- [x] Tokio/Rune **headless** wakeup coexistence using the existing `reqwest-websocket`; no replacement socket stack. Fully offline resolution (207 packages) and cold build succeeded on Rust 1.99.0 with real `jellyfin`/`tabbyfin-core` path dependencies and pinned Rune. Six tests pass in three consecutive runs: handle-update and poll+wake delivery without rendered frames, no-shell continuation/late drain, receiver drop, bridge abort, and reconnect. Report/logs: `C:/Users/lgpy/.vibe/worktrees/tabbyfin-b5accc2c29f2/feasibility-spike-rune-tokio/spikes/rune-tokio/REPORT.md` and `target/rune-tokio-spike/run{1,2,3}.log`. Mechanism A is the default candidate for shell-bound events and B for high-frequency streams; final architecture, windowed-loop wakeup, parallel tests, redirects/live-401/keep-alive timing, and performance remain open.
- [x] UniFFI async query/event/foreign-callback/cancellation spike and Android compile. Host 12/12 tests, bindgen/contract inspection, both ABI builds on Rust 1.99.0, Gradle, and shared-`pixel` runtime pass with JNA `@aar`. Core-side slot supersession plus atomic `commit_if_current` fixed the stale mutation; after-log proves accepted session 1 = active session 1 (`match=true`). Physical hardware, process death, background, system PiP/MediaSession, real server, casting/SyncPlay/downloads, and TV remain later verification gates.
- [x] Fluent-to-Kotlin **host** generation probe with plural/select coverage. Offline generator handles all 882 messages × 3 locales at base `f58f749c`; golden output is byte-reproducible, all IDs occur once per locale with no collisions, full-catalog Kotlin (2646 functions) compiles, and 58 fixture assertions plus 21 full-catalog runtime checks pass. Parent independently reproduced those results and the track fixed the helper's Windows UTF-8 and duplicate-check bugs. Open: production argument-type schema, number-formatting parity, locale-fallback policy, Android Gradle/runtime, and the newer credential message added after that base.
- [x] Android Keystore credential-adapter probe using `keyring-core` + `android-native-keyring-store` directly (the current keyring v1 `Entry` rejects Android). **Host/build/runtime gates PASS for the tested scope:** `C:/Users/lgpy/.vibe/worktrees/tabbyfin-b5accc2c29f2/uniffi-android-bridge-spike/spikes/keyring-android/REPORT.md`. After the offline-gap proof and one authorized fetch (`android-native-keyring-store` 1.0.0 + `combine` 4.6.10), 19/19 host tests, bindgen/no-secret contract inspection, both ABIs on Rust 1.99.0, JNI-symbol checks, and offline Gradle/APK inspection pass; packaged JNI exports survive stripping. Parent review fixed the JNI local-reference lifetime (retained `GlobalRef`), the legacy path (`{filesDir}/tokens/<account>`), fallback semantics, and permission writing. Check 7 ran on shared `pixel` API 36 with script exit 0: Android Keystore init, plaintext→Keystore migration and plaintext removal, roundtrip, worker-thread ordered probe, delete state, and process-restart `match=true` all passed. Independent Check 8 verified ordered logs, byte-identical concatenation, distinct app PIDs 4574→4639, zero 32-hex secrets/coded errors/FATAL exceptions, both screenshots, install/start gates, postclean `Success`, and empty device/process cleanup. **Clean-start caveat:** preclean returned `DELETE_FAILED_INTERNAL_ERROR`; package absence was not directly proven, and `sourceWasPlaintext=true` does not exclude a backend read error, so no stronger clean-start claim is made. Construction-time fallback, on-device Unix 0700/0600 modes, physical hardware, process death beyond force-stop/background/backup/multi-user, and real Jellyfin tokens remain unrun. The spike's richer local port proves a model, not drop-in integration with the production core queue at `445c015`; that integration is a separate gate. No physical device was used, and no further fetch is authorized.

**Exit:** reviewed go/no-go evidence for UI, video, and bridge. No full UI port before this gate.

### 1. Core extraction behind egui

- [x] First pure slice: move `local_queue` and its Fisher–Yates shuffle helper into `tabbyfin-core`, preserving the old app paths through re-exports. Targeted tests and the later full pinned-workspace run pass.
- [x] Second pure slice: move `track_languages` and its byte-identical language catalog into core. Its persisted types remain available at the old app path; the only source change is a test constructing its own `ClientInfo` instead of using app session code.
- [ ] Extract the remaining pure logic, then config/session and playback/downloads/SyncPlay/live/remote/cast vertical slices.
- [x] Shared audio/engine types moved out of config's player-facing API. Core owns the data and Serde representation; `player` re-exports the types and owns all mpv property translation. The config audio fixture re-serializes byte-identically; core/player tests, app regressions, and `cargo check --workspace --all-targets` pass.
- [x] Process-long Tokio runtime moved into core with the same two-worker configuration and `start`/`detach` semantics; egui keeps its old `crate::runtime` path through a re-export. The full workspace suite passes explicitly on Rust 1.99.0.
- [x] Added structured `CoreError` and `RequestSlot`/`SlotOwner`: full-owner claim, atomic commit-if-current, and release-on-exit implement non-negotiable 11. Stale/released and 64 concurrent ordering tests pass; the new message ID exists in every Fluent catalog. Controllers still need to adopt the primitive.
- [x] Ordered credentials extraction integrated at `445c015`: core owns the `CredentialStore` port and FIFO worker; the app retains the keyring/file platform adapter, dynamic token paths, all five call sites, and the revoke callback. Five core contract tests and two adapter tests pass, including ordering, take-and-delete, deterministic panic isolation, bounded flush, structured errors, fallback paths/permissions, and no-runtime/no-subscriber operation. Full workspace: **1072 passed, 0 failed** (app 910, core 32); clippy `-D warnings` passes. Android Keystore remains a separate unchecked probe below: the current keyring v1 `Entry` rejects Android by design, so a future adapter must use `keyring-core` + `android-native-keyring-store` directly.
- [x] Pure marker/skip-action micro-slice integrated at `73d5a03`: core owns chapters/segments and `SkipAction(s)`; app retains only Fluent labels and old paths through explicit re-exports. This breaks the config↔markers cycle before the full Config move. Five app tests moved to core and one Serde contract test was added; targeted tests, config byte-compat, player UI tests, full workspace (**1073 passed, 0 failed**; app 905, core 38), and clippy `-D warnings` all pass. Pre-existing `chapters()`/`from_server()` unit-coverage gap remains optional follow-up.
- [x] Persisted `Language` micro-slice integrated at `2e6486c`: core owns the enum, IDs/native names, locale matching, and injected `system_from`; the shell retains Fluent, number separators, and `sys_locale` discovery with test-English behavior. Old `crate::i18n::Language` paths remain through re-export. Three core tests cover moved locale matching, first-supported/English fallback, and Serde IDs. Targeted i18n tests, full workspace (**1075 passed, 0 failed**; app 904, core 41), and clippy `-D warnings` pass. One transient touch-sheet timeout in the first full run passed alone and in the repeated full suite; no unrelated code was changed.
- [x] Structured Jellyfin error mapping integrated at `a47fbc5`: `CoreError::from_jellyfin` owns every variant's stable code/message ID, carries only HTTP status (never response bodies, URLs, or connection details), and egui renders the same Fluent IDs through `describe_error`. Source review found no blocker. Two new core tests cover all variants and HTTP classes; focused error tests pass 3/3, full workspace passes **1077 passed, 0 failed** (app 904, core 43), and clippy `-D warnings` plus formatting/diff checks pass. An optional app-side renderer/mapper contract test remains a follow-up.
- [x] Canonical persistence golden fixtures integrated at `bbe50b0`: a synthetic all-47-field `Config` and mutually consistent `SignIns` pin both model→bytes and fixture→load→save byte identity for `config.toml` and `accounts.toml`. Every nested persisted field is explicit, so adding a field requires a deliberate fixture update; legacy upgrades remain separate tests. The permanent test passes after a fresh rebuild, full workspace passes **1078 passed, 0 failed** (app 905, core 43), and clippy `-D warnings` plus formatting/diff checks pass. The full Config move has not started.
- [ ] Introduce semantic `PlaybackEngine` and `Platform` ports plus stable domain/error models. Use the reviewed Shape C direction: core-owned session lifecycle/fencing, narrow semantic engine commands, explicit units and volume ownership; never export raw mpv commands or `Services`. Each logical request slot needs core-side supersession and a generation check immediately before every state mutation, with a regression test for the emulator-found stale-playback divergence.
- [ ] Migrate egui to consume the core; retain all current tests and add fake-engine/platform contract tests.
- [ ] Prove playback, downloads, SyncPlay, and reconnect work without UI frames.

**Exit:** current egui behavior/tests green; storage fixtures compatible; core contract tests green.

### 2. Rune browse shell beside egui

- [ ] Restore/sign-in/Quick Connect/multi-account, Home, library, item/person/search, images, basic Settings, keyboard/focus/accessibility, Fluent.
- [ ] Build the Rune component gallery and headless behavior tests with each screen.

**Exit:** agreed browse/auth flows match egui; large libraries, themes, locales, and sizes pass. No playback claim yet.

### 3. Rune playback and services

- [x] ANGLE now produces BGRA8 shared textures. Rune drew 233/233 and 232/232 frames at 720p/640x360 with correct colors and `hwdec-current=d3d11va`; legacy egui ANGLE and WGL runs showed GPU frames, correct colors, and no import errors. Integrated workspace: 1065 tests and clippy pass. Release CPU/pacing, 4K HEVC, other GPUs, and a manual real-config egui pass remain open.
- [ ] Selected video adapter, reporting/resume/tracks/subtitles/queue/transcode (including AV1)/reconnect and stream proxy.
- [ ] Downloads/offline, remote control, SyncPlay, casting, full Settings, update, OS integration, and desktop PiP.

**Exit:** current desktop parity checklist passes or every gap has explicit approval; real GPU/player-host/network/cast checks and Rune headless coverage pass.

### 4. Desktop cutover

- [ ] Rune becomes default; egui remains as rollback for one release.
- [ ] Keep existing Inno/AppImage/Flatpak/macOS packaging and libmpv/ANGLE pins; freeze Rune rev for release.
- [ ] Pin a compatible Windows DXC (`dxcompiler.dll`) in packaging. The host lacked it and wgpu fell back to FXC, failing egui's startup shader even without the ANGLE change (control reproduced). The local Edge DLL was only an ignored test workaround, not a packaging solution.

**Exit:** identical data works in both versions with no migration; rollback, packages, accessibility, performance, and hardware matrix pass. Remove egui only after the rollback window.

### 5. Kotlin phone/tablet

- [ ] Compose Material3 adaptive UI and ViewModels over UniFFI core.
- [ ] Media3 default plus optional mpv, Coil, Android Keystore with plaintext-token migration, Kotlin FGS/network/multicast adapters, normal activity/process lifecycle, MediaSession and system PiP.
- [ ] Keep legacy Android until parity.

**Exit:** emulator-suitable checks pass on shared `pixel`; real-phone video/background/IME/cutout/gesture checks pass, including process death, offline downloads, ASS, HLS, casting, PiP/MediaSession, and the known Media3 stereo-TrueHD issue.

### 6. Android TV and final cleanup

- [ ] Confirm the full TV feature scope before cutover. Recommended first vertical slice: browse, local playback, resume, tracks, and Jellyfin remote control; then SyncPlay/downloads. Hide casting where meaningless.
- [ ] Design TV mockups first; Compose for TV with leanback launcher/banner, overscan-safe 10-foot layouts, D-pad/remote keys, and MediaSession.
- [ ] Share feature modules with phone rather than duplicating them.
- [ ] Remove legacy UI/bridges and update CI/docs/screenshots only after all target gates pass.

**Exit:** every agreed TV screen works by D-pad alone and playback works on real Google TV. A TV emulator is used only if the user approves extending the shared emulator setup.

## Evidence log

| Gate | Evidence | Status |
|---|---|---|
| Base update | Port branch fast-forwarded to `78ea3fcb`; spike worktree initially created at `512e3a09` and corrected before edits. | Done |
| Rune UI | Report/addendum: `C:/Users/lgpy/.vibe/worktrees/tabbyfin-b5accc2c29f2/rune-ui-video-spike/spikes/rune-ui/REPORT.md`; captures/logs under its `target/rune-spike/{snaps,logs}`. Parent inspected all four PNGs and both font captures. Windows: 7/7 behavior, 4/4 focus, four headless PNG scenes pass after enabling `tooling`; app-owned browse/player/TV cursor decision recorded. Font fallback works but Inter shadows PUA U+E037; icon-first runs required. Interactive windowed keys, `ImageCache::fetch_keyed`, and macOS/Linux remain unrun; blurhash `Pixels` placeholder rendering is recorded separately below. | Windows UI/snapshots go; other targets and companion image path pending |
| Rune blurhash placeholder | Report: `C:/Users/lgpy/.vibe/worktrees/tabbyfin-b5accc2c29f2/rune-ui-video-spike/spikes/rune-blurhash/REPORT.md`; logs/PNG under `target/rune-spike/{logs,snaps}`. Fully offline check passed; 2/2 tests cover upstream vectors and byte-exact `Pixels` round-trip. Headless snapshot passed after the caption fix; parent inspected the final 73,492-byte PNG with correct letterboxing and full unclipped hash/dimensions. | Windows decode → `Pixels` → placeholder go; `ImageCache::fetch_keyed`, windowed/release/other targets pending |
| Rune video | Report: `C:/Users/lgpy/.vibe/worktrees/tabbyfin-b5accc2c29f2/rune-ui-video-spike/spikes/rune-video/REPORT.md`; logs/captures under its `target/rune-spike/`. Parent inspected software/WGL/ANGLE images and raw logs. Software color/orientation and scripted pause/seek/resize pass. WGL BGRA transport draws real frames with no error; the original ANGLE RGBA mismatch was fixed and verified separately below. Linux plan documented; interactive video keys, release CPU/pacing, and Linux/macOS GPUs unrun (UI snapshots pass separately above). | Windows software/WGL/ANGLE go; other targets pending |
| ANGLE BGRA producer | Plan/evidence: `C:/Users/lgpy/.vibe/worktrees/tabbyfin-b5accc2c29f2/angle-bgra-producer-spike/spikes/angle-bgra/PLAN.md` and harness `target/rune-spike/{logs,snaps,egui-gate}`. Parent inspected captures/logs: Rune Shared=233 and 232 with all draws complete, correct colors, `hwdec-current=d3d11va`; egui ANGLE/WGL GPU frames with no import errors. Player 13 passed; app-only 904 versus workspace/gallery 908 confirmed as feature unification. Integrated `cargo +1.99.0 test --workspace`: 1065 passed; workspace clippy `-D warnings`: pass. Dev Test Movie watch state restored and verified unplayed/0/0/no date. DXC packaging and manual/release/4K/other-GPU gates remain. | Integrated on Windows; hardening pending |
| UniFFI/Android | Report: `C:/Users/lgpy/.vibe/worktrees/tabbyfin-b5accc2c29f2/uniffi-android-bridge-spike/spikes/uniffi/REPORT.md`. Host 12/12, bindgen/contract, both ABIs on Rust 1.99.0, Gradle, and shared-emulator runtime pass with JNA `@aar`. Before-log `logcat-uniffispike.txt` proved stale mutation (accepted 1/active 2); after-log `logcat-uniffispike-after2.txt` proves coded `superseded`, accepted 1/active 1, `match=true`, empty AndroidRuntime log. Atomic slot implementation and three regression tests reviewed. | Feasibility go; target hardening pending |
| Android Keystore adapter | Report: `C:/Users/lgpy/.vibe/worktrees/tabbyfin-b5accc2c29f2/uniffi-android-bridge-spike/spikes/keyring-android/REPORT.md`; parent Check 8 evidence: `spikes/keyring-android/artifacts/check8-parent-{verification,cleanup}.log`. Host 19/19, both ABIs/JNI exports, offline Gradle/APK, and shared-`pixel` runtime pass. Migration, roundtrip, ordered worker-thread JNI, delete state, and restart `match=true` verified; independent log/secret/FATAL/screenshot/cleanup assertions pass. Preclean absence was not directly proven (`DELETE_FAILED_INTERNAL_ERROR`); construction-time fallback, Unix modes, physical/background/process-death/real-token gates and production core-port integration remain open. | Tested emulator feasibility go with clean-start caveat; production integration/hardening pending |
| Core queue extraction | `cargo test -p tabbyfin-core`: 15 passed, 2 suites. `cargo test -p tabbyfin ui_tests::queue`: 20 passed. `cargo test -p tabbyfin queue`: 57 passed. | Targeted slice done |
| Core track-language extraction | `cargo test -p tabbyfin-core`: 23 passed, 2 suites. App regressions: `config::tests` 19 passed, `ui_tests::settings` 40 passed, `playback::tests` 33 passed. `cargo fmt --all -- --check` and `git diff --check`: clean. | Targeted slice done |
| Core shared types | `cargo test -p tabbyfin-core -p player`: 37 passed, 4 suites. App: config 19, playback 33, settings UI 40 passed. Config audio fixture re-serializes byte-identically. `cargo check --workspace --all-targets`: 324 crates compiled, pass. Format/diff checks clean. | Targeted slice done |
| Core runtime + pinned full suite | Runtime moved without changing its two-worker/`start`/`detach` behavior. `CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 cargo +1.99.0 test --workspace`: **1062 passed, 0 failed** across all non-empty suites, including app 908, core 24, jellyfin 47+4+5, player 13, cast 20+12. Two earlier 120-second command windows interrupted compilation only; the resumed run exited 0. | Full pinned suite done |
| Core errors + request slots | `cargo +1.99.0 test -p tabbyfin-core`: 27 passed, including stale/released owners and 64 concurrent orderings. `cargo +1.99.0 test -p tabbyfin i18n::tests`: 5 passed. Core clippy with `-D warnings`: pass. Resumed `cargo +1.99.0 test --workspace`: **1065 passed, 0 failed** (app 908, core 27); the first 300-second window expired after compilation, not on a test failure. | Full pinned suite done |
| Core credentials | Commit `445c015`. Independent read-only review found and parent fixed a panic-test race before building. Targeted Rust 1.99.0 offline run: five new core tests plus two new adapter tests and four existing credential-related app tests pass. `cargo +1.99.0 test --offline --workspace`: **1072 passed, 0 failed** (app 910, core 32); workspace clippy `-D warnings`: pass. Service/account/path/file-permission compatibility retained; Android Keystore adapter not claimed. | Integrated on desktop; Android adapter pending |
| Core markers | Commit `73d5a03`. Source review found no blocker; compiler caught and parent removed two accidentally widened re-exports before the final run. Six targeted core tests pass; full offline workspace **1073 passed, 0 failed** (app 905 after five tests moved, core 38 after six arrived); clippy `-D warnings`: pass. Config serialization and localized labels preserved. | Integrated; optional server-parser coverage pending |
| Fluent Kotlin | Report: `C:/Users/lgpy/.vibe/worktrees/tabbyfin-b5accc2c29f2/fluent-kotlin-spike-prep/spikes/fluent-kotlin/REPORT.md`; durable checker `spikes/fluent-kotlin/check-ids.py`. Parent independently reproduced golden equality, 58 fixture assertions, 21 full-catalog checks, and 882/882 IDs per locale with no duplicates. Helper UTF-8/duplicate bugs fixed and negative-tested. | Host feasibility go; schema/number/fallback/Android open |
| Tokio/Rune wakeup | Report: `C:/Users/lgpy/.vibe/worktrees/tabbyfin-b5accc2c29f2/feasibility-spike-rune-tokio/spikes/rune-tokio/REPORT.md`; raw `target/rune-tokio-spike/run{1,2,3}.log` inspected by parent. Fully offline 207-package resolve/build; real production path deps; 6/6 tests in three consecutive serial runs, no fetch and no firewall prompt. Both delivery mechanisms work headlessly; no-shell, cancellation, and reconnect behavior proven. | Headless feasibility go; windowed/parallel/performance pending |
| Core language | Commit `2e6486c`. Three targeted core tests and four app i18n tests pass. Full offline workspace **1075 passed, 0 failed** (app 904 after one test moved, core 41 after three arrived); clippy `-D warnings`: pass. First full run had one touch-sheet timeout; the exact test passed alone (0.16 s) and the repeated full suite passed, recorded as transient. Serde IDs and test-English/system-locale behavior preserved. | Integrated |
| Core architecture | Current-base report reviewed: config exposes `player` audio types (`Channels` is serialized); playback/downloads have a call cycle; `NowPlaying` mixes domain state with video/command handles; core candidates contain localized strings. Shape C and fixture/contract-test order recorded above. | Research done; types slice done; controllers pending |
| Desktop parity/cutover | Not started. | Not run |
| Kotlin phone/tablet | Not started. | Not run |
| Android TV | Not started; full TV scope needs confirmation before cutover. | Not run |
