# Android: phones and tablets on Rune's host

**Goal:** Tabbyfin on Android phones and tablets, driven by touch. It's the same Rust app as on the desktop, started through Rune's Android host (`dev.rune.RuneActivity` / `RuneView`: a Kotlin `SurfaceView` + `Choreographer` driving Rune's `LayerHost` over JNI), so the API client, the pages, the cozy look (`DESIGN.md`), SyncPlay and remote control come along. There's no separate Kotlin UI: `MainActivity.kt` only hosts the RuneView over the video surface and hands Rust the directories and the JavaVM (below).

**Status:** the Rune port builds for Android against Rune's host (`cargo check` for arm64 and x86_64), and `packaging/android/build.sh` packs it without Gradle (debug-signed, and release-signed per ABI from the CI secrets as before). Verified on the API 36 emulator with a release-profile APK: the app launches through RuneView, reaches the sign-in screen, and the server field takes the URL keyboard. A debug-profile build crashes the emulator's SwiftShader Vulkan when wgpu names objects under its debug flags, so test on the emulator with `--release` APKs (as CI's are); the SystemUI ANR dialog the very slow first frame draws on software rendering is the same emulator cost, not an app hang (the screen behind it is live). The rest of the behaviour below (Home, libraries and item pages, system Back to Escape, the session kept across restarts, both players drawing into a surface under the app's, downloads carrying on in the background, cast discovery) is what the Rune host reproduces from the eframe host and is being re-verified on a phone as the port lands; playback is not yet re-measured under Rune.

- **Phones and tablets first.** Android TV comes later; the keyboard cursor (`browse::Browse`, `keys.rs`) already suits a D-pad, so most of TV is a launcher entry and a 10-foot layout.
- **Devices:** Android 8 (API 26) and newer, where AHardwareBuffer and Vulkan 1.0 are available. arm64-v8a first, x86_64 for the emulator.

## Decision

Both players, as [Findroid](https://github.com/jarnedemeulemeester/findroid) has them (see the video spike below for the measurements):
- **Media3 (ExoPlayer) by default,** with Jellyfin's ffmpeg audio extension (`media3-ffmpeg-decoder`, for DTS, TrueHD and the like) and tunneled playback. It keeps HDR on an HDR screen and uses the least CPU in the app at 4K.
- **libmpv as a setting** (mpv-android's build), for what Media3 plays badly: ASS subtitles with their styling, and anything Android's decoders can't take. It runs with `vo=gpu-next`, `gpu-context=android`, `hwdec=mediacodec`, `ao=aaudio`, `profile=fast` and a `fonts.conf` for the system's fonts.
- **Both draw into a SurfaceView,** never through the CPU: on the test phone that's every frame of 4K60 HDR10 at about 1.6 to 1.8 W, where copying the frames to the CPU loses most of them. The SurfaceView sits under the RuneView surface, which the app declares transparent (`WindowOptions { transparent: true, .. }`, Android only) so the player page's controls show.
- **Both are backends behind the `Player` API.** Media3's translates the app's commands, as `media3.rs` does in the spike. Track selection, external subtitles and delays are built for it, and its subtitle cues are drawn in the app.

## Scope

**First release:** sign-in (password and Quick Connect, several accounts), Home, libraries, search, item pages, playback with server reporting, resume, audio and subtitle tracks, and Settings. Portrait and landscape on phones and tablets.

**Later:** SyncPlay and remote control (they compile as-is, but need care around the app going to the background), Android TV, picture-in-picture, background audio.

**Chromecast** is built, through Jellyfin's own receiver app (the one the web client and Jellyfin's Android app cast to) rather than Google's Default Media Receiver: the receiver negotiates, transcodes and reports to the server itself. It's driven over the cast channel only (it opens no websocket, so the server can't forward remote control to it), with the same Rust sender as the desktop. On a phone that means a Wi-Fi multicast lock while mDNS discovery runs, the hardware volume keys for the TV while casting, and a connection that carries on while the app is in the background. Plan in [`chromecast.md`](chromecast.md). A phone casting to a real Chromecast or Google TV is still to be tried.

## The host, entry, and composition

What changed from the eframe/GameActivity host, and what replaced it:

- **No GameActivity, no `android_main(AndroidApp)`.** `MainActivity` (Kotlin) subclasses `dev.rune.RuneActivity`. Loading `libtabbyfin.so` triggers the app's own `JNI_OnLoad` (`crates/app/src/lib.rs`), which calls Rune's `rune::__android::jni_on_load(vm, android_start)` — registering RuneView's natives and the app entry Rune runs at RuneView init — then stores the JavaVM and registers `MainActivity`'s three natives (`nativeInitTabbyfin`, `nativeUnmetered`, `nativeCastVolume`, in `crates/app/src/android.rs`).
- **Entry order.** `RuneView`'s init runs the app entry, and the entry loads the config, so everything the config needs must happen before the RuneView exists. `MainActivity.onCreate` therefore calls `nativeInitTabbyfin(filesDir, externalFilesDir, cacheDir)` *before* `super.onCreate` builds the RuneView. That sets `TABBYFIN_CONFIG_DIR` (internal storage), `TABBYFIN_DOWNLOADS_DIR` (the external files dir, when there is one), writes `fonts.conf` and sets `FONTCONFIG_FILE`, applies `debug.tabbyfin.env`, and hands the JavaVM plus a global reference to the activity to `player::android::init`.
- **Composition.** After `super.onCreate`, `MainActivity` reparents the RuneView into a `FrameLayout` over an empty host view: the video's SurfaceView goes *inside* that host (`VideoSurface.setHost`), the RuneView stays on top. `MainActivity` calls `setZOrderMediaOverlay(true)` and `setSurfaceTranslucent(true)` on the RuneView, the app window requests transparency, and the manifest theme (`res/values/themes.xml`) is translucent with a transparent background. Media3Bridge and `player::android::place_surface` are unchanged: they draw into the video surface wherever the app draws nothing.
- **IME, insets, keyboard.** Gone entirely from `android.rs`: Rune's `RuneInputConnection` is the IME (composing spans, surrounding-text queries, editor action), Rune's Kotlin reports system-bar/cutout insets as `Cx::safe_area()` and the soft keyboard separately as `Cx::keyboard_inset()`, and a field's `keyboard::Kind` maps to Rune's `InputMode` in the field widget (`widgets/field.rs`). There is no diffing of a keyboard-held copy of the text, no focus-change reset, and no GameTextInput key-press workarounds. `app::view` pads its content wrapper by `safe_area` with the keyboard inset as the bottom floor (zero on the desktop), so forms clear the bars and the keyboard; the backdrop still fills the window.
- **Back.** Rune's host routes system Back as `Key::Escape` through a synchronous frame and asks whether the key was consumed; unconsumed, `RuneActivity` moves the task to the back (the state survives launcher re-entry) rather than finishing. The app's capture handles Escape as before (dialogs, menus, the player, back). No `goes_back` question to Java.
- **Lifecycle.** Also gone: exiting the process in `onDestroy`. Rune's host detaches the surface on background and reattaches it on return (the runtime, state and GPU device survive), and `RuneView.onDestroy` tears the host down synchronously; the activity's `configChanges` keep it from being recreated for rotation and the other listed changes. The app must still pause playback (or keep its audio going), keep its tokio tasks alive, and save the config when paused, since the process can be killed without warning after that.
- **Theme and bar icons.** Rune reports the system's night mode (`cx.system_dark()`); the status/navigation bar icons follow the app's theme through `player::android::light_system_bars` → `MainActivity.setLightSystemBars` (platform insets controller on API 30+, legacy flags below), deduplicated in `android.rs`. (Wiring that call, and the casting volume steps below, from the app's poll/view is the one piece the port still owes: `android::set_light_system_bars`, `android::set_casting` and `android::take_volume_steps` are the hooks, shaped exactly as the old per-frame `after_frame` calls were.)
- **No autofocus:** the sign-in form doesn't focus its first field at launch, since that opens the keyboard over a form not yet seen.
- **Environment:** an app gets no environment, so the system property `debug.tabbyfin.env` stands in for it: `adb shell setprop debug.tabbyfin.env "RUST_LOG=debug"`, then restart the app (the value needs quoting inside the adb shell when it has `;`).

What `crates/app/src/android.rs` still owns: the directories/`fonts.conf`/property environment above, the device name (`ro.product.model`), the metered-network flag (`nativeUnmetered` → `downloads::set_unmetered`), the multicast lock for casting, the downloads notification, and the casting volume-steps queue (`nativeCastVolume` gates on the casting flag).

## Build and packaging

No Gradle anywhere. `packaging/android/build.sh` follows Rune's no-Gradle script shape (`scripts/android-run.sh` in the Rune clone): `cargo ndk` builds `libtabbyfin.so` per ABI, the Kotlin compiler (the pinned `kotlin-compiler-embeddable` jar, run on the JDK) compiles Rune's host sources — read from the `rune` git checkout cargo fetched, or `$RUNE_ANDROID_SRC` — together with `MainActivity.kt`, `javac` compiles `VideoSurface.java`, `Media3Bridge.java` and `DownloadService.java`, `d8` dexes them with the pinned dependency jars, and `aapt2`/`zipalign`/`apksigner` from the SDK's newest build-tools pack and sign the APK. Dependencies are fetched once into `target/android-deps` (Media3 1.8.0 and HLS from Google Maven; Jellyfin's `media3-ffmpeg-decoder 1.8.0+1` from Maven Central, its `.so`s riding in the APK per ABI; Guava and the small annotation jars the POMs name; Kotlin stdlib and compiler). mpv's libraries still come from mpv-android's release APKs (`mpv-android.lock`). Nothing is shrunk: there is no R8 step any more, so the dex carries Media3 whole (the release APKs are correspondingly larger than the Gradle ones were).

- `crates/app` is a library (`lib.rs`) that the desktop's `main.rs` runs. For Android, `cargo ndk . rustc --lib --crate-type cdylib` builds it as `libtabbyfin.so`; the crate itself stays `rlib`, so desktop builds don't link a second copy. Android's entry is `android_start` in `lib.rs`, exported through the app's own `JNI_OnLoad` (above), not `rune::android_main!`. The app's direct Android dependencies are `jni-sys` (the version the player crate uses), `paranoid-android` (logcat at tag `tabbyfin`, `adb logcat -s tabbyfin`) and `android_system_properties`; there is no winit/AndroidApp dependency in the app any more (Rune's own winit-linked glue is its no-op `android_main`).
- `packaging/android/` is a plain project: the manifest (`io.github.lgpy.tabbyfin`, the Flatpak's ID; `INTERNET`, `WAKE_LOCK`, the foreground-service and notification permissions, cleartext HTTP for LAN servers; `adjustNothing` soft input, as Rune asks; no backups: `allowBackup="false"` and `res/xml/data_extraction_rules.xml` keep the token files and the config out of Auto Backup, `adb backup` and device-to-device transfer; Rune's clipboard provider), the launcher icon (an adaptive icon of two vector drawables, the dark theme's plum backdrop with the mascot's glow, and the mascot inside the mask's 66-dp safe circle, which `make-icon.py` writes from `packaging/tabbyfin.svg`), and `src/main/java/io/github/lgpy/tabbyfin/` with `MainActivity.kt`, `VideoSurface.java`, `Media3Bridge.java` and `DownloadService.java`. The Java/Kotlin is AndroidX-free (platform notifications, insets controller and window flags), as Rune's host is.
- `packaging/android/build.sh [--release | --sign | --unsigned | --sign-only] [--abi .]` builds the library into `target/android/tabbyfin/` and packages it; mise tasks `android:build` (both ABIs) and `android:install` (the connected device's ABI, then starts it) are unchanged. `--release` optimises the library but still makes the debug-signed APK (signed with the standard `~/.android/debug.keystore`, created if missing, so it installs over a debug build), with every ABI built in. A debug library is ~500 MB of debug info.
- **The release** (`--sign`): the library in release and a release-signed APK per ABI in `build/outputs/apk/release/` (with the library's symbol table stripped). The version is the workspace's in `Cargo.toml`; `build.sh` reads it and the version code is that version as a number times ten (0.4.0 is 4000), plus 1 for arm64-v8a and 2 for x86_64, and a debug APK ends in 0.
- **The signing key** never enters the repository. `build.sh --sign` reads it from `TABBYFIN_KEYSTORE` (the file), `TABBYFIN_KEYSTORE_PASSWORD`, `TABBYFIN_KEY_ALIAS` and `TABBYFIN_KEY_PASSWORD`; CI takes it from the repository's secrets `ANDROID_KEYSTORE` (the file in base64), `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD`. Losing the key means no update can install over the app again, so keep a backup outside the machine. To make it and hand it to CI (`keytool` is the JDK's, under `mise exec --`):

  ```sh
  keytool -genkeypair -keystore tabbyfin-release.jks -alias tabbyfin -keyalg RSA -keysize 4096 -validity 10000
  base64 -w0 tabbyfin-release.jks | gh secret set ANDROID_KEYSTORE
  gh secret set ANDROID_KEYSTORE_PASSWORD
  gh secret set ANDROID_KEY_ALIAS --body tabbyfin
  gh secret set ANDROID_KEY_PASSWORD
  ```
- CI's `android` job builds the debug-signed `--release` APK on every push and uploads it as `tabbyfin-android-debug`. On a `v*` tag it builds with `--unsigned` and then signs with `--sign-only` in a step of its own, the only one that sees the key from the secrets above (so no build script runs code with the key in its environment), and the release job publishes the release-signed APK per ABI with the desktop packages; a tag without the secrets fails that job, and so the release.
- **Stores, later:** the main F-Droid repository builds everything from source, and the APK holds prebuilt native code (mpv-android's libmpv and ffmpeg, Jellyfin's ffmpeg extension for Media3), so it would need libmpv built with mpv-android's buildscripts first. IzzyOnDroid takes the GitHub release's APKs as they are. The Play Store wants an app bundle and its own upload key.

## Downloads

The desktop's downloads (`docs/PLAN.md`, *Downloads*) with what a phone adds:
- **In the background:** Android stops drawing an app's frames once it's in the background, so nothing in the queue may wait for a frame: the transfers run in two workers on tokio that take the next item themselves. While any runs, `DownloadService.java`, a `dataSync` foreground service with a partial wake lock, keeps the process alive; the workers start, update and stop it (`android::downloads_notice`), and its notification shows the first transfer's progress and how many more are to come. A tap on it opens the app. Android 13 and newer ask for the notification permission when the first download starts; without it the service still runs, with no notification. Swiping the app away ends the process, and the next launch carries on from the `.part`.
- **Wi-Fi only:** *Download over Wi-Fi only* (Settings > Downloads, Android only, on by default). `MainActivity` reports whether an unmetered network is there (`nativeUnmetered`, from a default network callback); without one the workers wait, and a transfer under way stops and goes back to the front of the queue, to resume from its `.part`. Leaving Wi-Fi breaks the connection about a quarter of a second before the callback says so (on the emulator), so a transfer that fails with Wi-Fi only on waits up to 3 s for the network to settle, and waits for Wi-Fi rather than failing if it turns metered. The notification and the Downloads page say "Waiting for Wi-Fi".
- **What waits for the app in front:** toasts, saving the queue, and an offline session's retry of the server (`App::tick_reconnect`) run on frames, so they happen when the app is opened again; the transfers don't wait for them.
- **Storage:** the app's external files dir, which the Settings section shows.
- **Playing:** Media3 reads the `file://` URL and the external subtitles' files through a `DefaultDataSource` (`Media3Bridge`), mpv as it does on the desktop.
- **Touch:** the Downloads page's round buttons (40 across on a phone) sit a 48-point target apart with touch, so each answers its own.

## What the desktop code assumes

Android is `target_os = "android"`, not `"linux"`. Code gated on `target_os = "linux"` (`ash`, `zbus`, the EGL video path) drops out, while code gated on `not(any(windows, target_os = "macos"))` applies and has to be checked case by case.

| Area | Desktop | Android |
|---|---|---|
| Player process (`player::is_host_process`, `host.rs`) | libmpv in a player host process, the same executable re-run | In-process, always (`Player::spawn`): Media3 by default (`media3.rs`, `Media3Bridge.java`), mpv-android's libmpv as the *Player* setting; both draw into `VideoSurface.java`, placed by `android.rs` in the player crate |
| GPU backends | Vulkan with GL fallback on Linux | Rune's host probes Vulkan then GLES per surface. On the emulator a debug-profile build crashes in SwiftShader Vulkan when wgpu names objects under its debug flags (Rune has no instance-flag override; the old egui build cleared them itself), so test on the emulator with a `--release` APK, as CI's are |
| Config and logs (`config.rs`, `ProjectDirs`) | Platform config dir | `nativeInitTabbyfin` sets `TABBYFIN_CONFIG_DIR` to `filesDir`, so config, logs and image cache all go there; the image cache belongs in the cache dir, which the OS may clear |
| Downloads (`config::downloads_dir`) | Platform local data dir | `nativeInitTabbyfin` sets `TABBYFIN_DOWNLOADS_DIR` to `getExternalFilesDir` + `downloads`: shared storage with the room for films, still the app's own and deleted with it |
| Tokens (`credentials.rs`) | System keychain, `tokens/` file fallback | keyring has no Android store, so the `tokens/` fallback in app-private storage; Android Keystore through JNI later |
| Theme (`theme.rs`) | XDG portal on Linux | The activity's night mode, as Rune's system appearance (`cx.system_dark()`) |
| Update check (`update.rs`) | Checks GitHub releases | Off, and its Settings row hidden; the store updates the app |
| Window placement (`window.rs`) | Saved size and position | Not applicable (no placement is restored on Android) |
| Device name (`session.rs`) | Host name | The phone's model (`ro.product.model`) |

**Lifecycle.** Android destroys the window surface when the app goes to the background and when the screen rotates (unless the activity handles rotation itself, which it should, and the manifest's `configChanges` lists). Rune's host detaches its runtime on surface loss and reattaches it on return; the app must pause playback or keep its audio going, keep its tokio tasks alive, and save the config when paused, since the process can be killed without warning after that.

## Touch UI

The cozy look stays. What changes is everything that assumes a mouse, a keyboard and a wide window. New pieces are reusable widgets in `widgets/`, mocked up before they're built.

- **Layout sizes:** `layout.rs` decides them each frame from the width the app lays out in: compact (under 600 dp wide), medium (under 840) and expanded. They apply with touch only (`layout::touch`, Android, or a test's `set_touch`), so the desktop is always expanded. On compact screens Spotlight's frame floats over the page: a top row with the mascot or Back, Search, SyncPlay, the cast button and the account, and a dock with the desktop bar's tabs (Home, each library view, Favorites; the rest in *More*), Settings in the account menu (`docs/PLAN.md`, *On a phone*); Home leads with a backdrop band and the words under it, its shelves stacked; pages keep 16 dp from the sides instead of 24 and room at their end for the dock; the item page is laid out like a card (`views/item/compact.rs`: the poster, or an episode's still, centred on the dimmed backdrop, the title, meta and genres centred under it, Play across the page with what's left under Resume, the other actions as round buttons named under them, and the synopsis's first four lines with *More*), a series picks its season from a shelf of season posters with the next episode's season open from the start, episodes are rows of their still, number and name, runtime and Watched toggle with two lines of overview under them, the cast are round faces and "More like this" smaller posters; the library's toolbar has a Filters button (lit while anything is filtered), the count and the sort, and the filters are rows of a dialog the button opens over the page blurred, each choice applying as it's picked, genres and tags on a page of the dialog of their own; the grid makes its cards as wide as fill a row, three across a phone in portrait (with touch at any size); Settings is a list of its sections with a field of its own, each opening on its own page, with each control under its label; the sign-in column and dialogs fit the width. Shelves keep scrolling sideways, without their arrows. The top row and dock slide away while the page scrolls down and back as it scrolls up, at the page's top and on another page (`HidingBar`, from the scroll each page's main area reports through `backdrop::scroll_edge`); a page that would fit without them keeps them, and the dock goes while the soft keyboard is up.
- **Touch targets:** at least 48 dp. Menu rows (`popup::row_height`) and list rows (`ListRow`) are drawn 48 tall with touch; smaller controls keep their look and answer touches over 48 dp round their centre (`layout::grow`): `RoundButton`, `select`, `segmented`, `tabs`, `stepper`'s buttons, filter pills and switches. Cards and the item page's 42-dp squares are already near or over it.
- **Menus are bottom sheets:** with touch every `PopupMenu` and `popup::panel` (selects, the item and More menus, version pickers, genres and tags) opens as a sheet from the bottom edge (`widgets/sheet.rs`) instead of hanging from its button: the page dimmed, a handle and a title, 56-dp rows. A tap on the page, Back or pulling it down closes it. The top bar's account menu and SyncPlay panel stay hung from their buttons (`PopupMenu::hung`, `popup::OnTouch::Hung`), with the same 56-dp rows.
- **Hover:** the menus open with a tap (a click), and a long press opens what a right click does: a card's or row's item menu, and on the genres and tags popover a pill's clearing (its hint says so with touch). Tooltips and hover tints stay as they are, unseen.
- **Scrolling:** kinetic scrolling by drag, one axis at a time. A drag on a shelf is the row's or the page's, by its first 8 points (`widgets/shelf.rs`), so the page scrolls from a shelf too. A flung row coasts (`smooth_scroll::Fling`, with egui's decay), and so does the page, from a shelf or its own drag: on the pages with shelves (Home, the item page, `smooth_scroll::page`) every page fling is a `smooth_scroll::Coast` rather than egui's own, so a touch anywhere stops any fling, and a page still moving never carries on under a row being dragged. The library's letter bar scrubs: a drag along it jumps to each letter it reaches, with that letter in a bubble beside the bar.
- **Text input:** Rune's host is the IME (above); the keyboard's kind per field (`keyboard.rs`'s `Kind`, mapped to Rune's `InputMode` by the field widget: the URL layout for a server address, no suggestions for a name, a Search action key in a search box, and a password keyboard); and the field the keyboard has just opened or grown over scrolling itself back into view, through the scroll area it sits in (Rune scrolls a focused field above its keyboard inset).
- **Back:** Rune's host (above); left: predictive Back's animation.
- **Safe areas:** `app::view` pads the content by `Cx::safe_area()` (keyboard inset as the bottom floor), and the status and navigation bar icons follow the theme (above), still so when the player closes and they come back. The player draws the video edge to edge, under the hidden bars and the display cutout (`VideoSurface.watching` asks for `SHORT_EDGES` on Android 9 to 14; 15 and newer draw there anyway), and keeps its controls inside the insets, as far in on both sides so they stay centred on the picture.
- **Player page:** done (`views/player/touch.rs` for the gestures, `phone.rs` for the controls). A tap shows or hides the controls; a double tap on the left or right third skips 10 s, and further taps there in quick succession skip again; a sideways drag seeks, with the time and the trickplay thumbnail in the middle; an up and down drag sets the brightness (left half) or the volume (right half). The controls are the phone's own with touch (`layout::touch`, at any size): Back and the title along the top, with the chapters, a subtitles toggle (a long press opens the subtitle tracks) and the settings at the right; play/pause in the middle between the 10-second skips and the previous and next episode; the clock over the seek bar along the bottom. There's no volume slider or fullscreen button. The menus open as a side sheet at the right, the full height: the settings menu's tabs, with the versions under General, or the chapters. While the player is open the window stays on, in landscape, with the system bars hidden (`VideoSurface.watching`), and the brightness goes back to the system's when it closes. Left: picture-in-picture and a `MediaSession`.

## Video spike (history)

About a week, on a throwaway branch: both players playing the dev server's media and a real 4K HEVC HDR file on a phone. The branch is kept as the `spike/android-video` tag. Everything in this section was measured there, under the eframe/GameActivity host; the run knobs it names (`TABBYFIN_PLAYER=media3`, `media3sw`, `mpvsv`, `media3sv`, `media3gpu`), `SpikeLog.java`, `files/spike.log` and `player::stats` are that tag's and are not in the code now. Of the aids, only `SPIKE_DEBUG_ASSERTIONS` is left, in `packaging/android/build.sh`. The app's player is chosen by *Settings* (`config.android_player`, Media3 unless set to mpv). The CPU-copy and AHardwareBuffer-import paths it weighed are not how either player runs today: both draw into the SurfaceView, as the spike's SurfaceView runs proved out.

**On a phone** (Snapdragon 7 Gen 3, Adreno 720, Android 16, a 1200x2664 HDR10/HLG/HDR10+ screen, on battery; runs start playback, wait 8 s, then sample 15 s; codec means the media codec processes, system is all 8 cores):

| Run | Shown | Drops | App CPU | Codec CPU | SurfaceFlinger | System CPU | Power |
|---|---|---|---|---|---|---|---|
| Home screen, idle | - | - | 0% | 0% | 0% | 15% | 735 mW |
| libmpv, CPU copy (`mediacodec-copy`, `vo=libmpv`), 1080p24 | 24 fps | 2 | 92% | 11% | 9% | 192% | 1832 mW |
| libmpv, CPU copy, 4K60 HDR10 | 17-20 fps | about 40/s | 147% | 86% | 8% | 297% | 2957 mW |
| libmpv, SurfaceView (`mediacodec`, `vo=gpu`), 1080p24 | yes | 0 | 42% | 9% | 21% | 197% | 1539 mW |
| libmpv, SurfaceView, 4K60 HDR10 | yes | 0 | 92% | 31% | 35% | 255% | 2320 mW |
| Media3, SurfaceView, 1080p24 | yes | 0 | 55% | 16% | 30% | 198% | 1464 mW |
| Media3, SurfaceView, 4K60 HDR10 | yes | 0 | 53% | 28% | 32% | 202% | 1723 mW |

- **Same hardware:** both players decode with Qualcomm's `c2.qti.avc.decoder` and `c2.qti.hevc.decoder`, and neither decoder drops frames.
- **The CPU copy can't keep up at 4K60:** libmpv's copy back to the CPU and its software rendering drop most frames there, at the highest power.
- **The SurfaceView runs** put a SurfaceView over the player page, 16:9 across the width, and the player draws straight into it. Both show every frame. At 1080p they cost about the same. At 4K60 HDR10, Media3 uses about 600 mW (25%) less power, and about 40 points less of a core in the app.
- **Media3's CPU path doesn't run on this phone:** Qualcomm's decoders only produce GPU-compressed buffers, even with `USAGE_CPU_READ_OFTEN` asked for, and `Image.getPlanes()` aborts the app. With GPU-only frames (`media3gpu`: a `PRIVATE` `ImageReader`, each frame acquired and released, nothing drawn) it decodes 4K60 at about 1580 mW. That's the starting point for importing its AHardwareBuffers into wgpu.
- **Seek times aren't comparable:** libmpv's (15-50 ms) and Media3's (300-600 ms) count from different events.
- **The app's CPU includes the player page,** which repaints every frame.
- **Subtitles:** libmpv on the SurfaceView renders them itself (the 1080p run showed the SRT cue). Media3 doesn't render any yet.

**What mpv can do on Android** (mpv's manual): `hwdec=mediacodec` without the copy needs `--vo=gpu --gpu-context=android` (mpv drawing to an `android.view.Surface` it owns, as here) or `--vo=mediacodec_embed` (no subtitles, OSD or filters). It also cuts 10-bit to 8, so HDR is tone-mapped to SDR. libmpv can't hand frames to the wgpu UI without the CPU copy. Media3 can either have its AHardwareBuffers imported into wgpu or draw to a SurfaceView, which can keep HDR on an HDR screen.

### How Findroid does it

[Findroid](https://github.com/jarnedemeulemeester/findroid) (a native Kotlin Jellyfin client) ships both players behind Media3's `Player` interface: `MPVPlayer` implements it, so one player screen (Media3's `PlayerView`, whose SurfaceView both draw into) drives either.
- **The default is ExoPlayer,** with tunneled playback on, and Jellyfin's `media3-ffmpeg-decoder` extension for the audio Android lacks (DTS, DTS-HD, TrueHD). Its README says ASS styling is limited.
- **mpv is a setting** (with libmpv built by Findroid's author): `vo=gpu-next` by default (`gpu` as a choice), `gpu-context=android`, `hwdec=mediacodec` (or `mediacodec-copy`, or `no`), `ao=aaudio` (or `audiotrack`, `opensles`). The SurfaceView's surface is attached on creation, with `force-window=yes` and `vo` set; on destruction, `vo=null` and `force-window=no`. Like `mpvsv` here.
- **mpv details we don't have:**
  - A `fonts.conf` in mpv's config dir that points fontconfig at `/system/fonts` and `/product/fonts`, so libass finds the system's fonts. (We have this one, written by `android::init`.)
  - `profile=fast` and a 64 MiB demuxer cache.
  - `hwdec-codecs` limited to the main codecs.
  - An audio session ID, audio focus (pausing when another app takes it), and `audio-set-media-role`.
- **Around the player** (whichever it is): the screen kept on while playing, immersive mode, cutout insets for the controls, picture-in-picture, a `MediaSession`, and touch gestures (`PlayerGestureHelper`).
- **Direct play only** (`static=true`): it posts playback info with a device profile, but doesn't transcode.

### Measured again, with Findroid's settings

- **libmpv** (`mpvsv`): `vo=gpu-next`, `ao=aaudio`, `profile=fast`.
- **Media3** (`media3sv`): tunneling asked for, and Jellyfin's ffmpeg audio extension (`media3-ffmpeg-decoder` 1.8.0+1, `EXTENSION_RENDERER_MODE_ON`).

Three runs each, alternating the players. A fourth round stalled on Wi-Fi (Media3 rendered 71 frames in 20 s) and is left out.

| Run (mean of 3) | Shown | App CPU | Codec CPU | System CPU | Power (each run) |
|---|---|---|---|---|---|
| libmpv, SurfaceView, 1080p24 | every frame | 44% | 8% | 187% | 1308 mW (1239, 1340, 1345) |
| Media3, SurfaceView, 1080p24 | every frame | 58% | 15% | 203% | 1349 mW (1272, 1522, 1254) |
| libmpv, SurfaceView, 4K60 HDR10 | every frame | 91% | 29% | 251% | 1597 mW (1607, 1548, 1637) |
| Media3, SurfaceView, 4K60 HDR10 | every frame | 53% | 27% | 214% | 1770 mW (1944, 1698, 1669) |

- **No power gap left:** with `gpu-next` and AAudio, libmpv draws about as much power as Media3 at 1080p, and slightly less at 4K. The earlier 25% gap at 4K came from libmpv's `vo=gpu` (2320 mW) and AudioTrack. Media3 still uses less of a core in the app at 4K.
- **The 4K clip has no audio track,** so tunneling (which pairs the video with the audio) can't have been active in those runs. At 1080p it made no measurable difference. Whether the decoder actually tunneled wasn't confirmed.
- **Audio** (a copy of the 1080p movie with DTS and TrueHD tracks, made with Jellyfin's ffmpeg: "Audio Codecs Test (2024)"): libmpv decodes both itself. Media3 played the DTS track with this phone's licensed decoder (`c2.DTS.audio_decoder`, which many phones don't have). It reports TrueHD as playable only through the ffmpeg extension, since the phone has no TrueHD decoder. So Media3 needs the extension: about 1.5 MB of native code per ABI.
- **Subtitles:** Media3 without its `PlayerView` would have its cues drawn in egui. mpv renders them itself, ASS included, but needs the `fonts.conf` above for the system's fonts.

**Not checked:** whether HDR actually reaches the screen as HDR (a screenshot can't show it); battery over a long session (the 15 s windows show the draw, not a percentage per hour); a second phone.

## Milestones

| Milestone | Effort | Done when |
|---|---|---|
| **Hello Android** | S-M | A Rune window with the cozy backdrop runs on a phone; `android:build` and the CI APK work. |
| **Platform gaps** | M | The table above is handled; sign-in and Home work by touch. |
| **Video spike** | M | The decision is written down (above, *Video spike (history)*). |
| **Playback** | L | Media3 (default) and libmpv (a setting) play on a SurfaceView under the RuneView, with reporting, resume, tracks and subtitles, and the touch player page. |
| **Touch layout** | L | Layout sizes, Spotlight's frame and Home on a phone, touch targets, long-press menus, insets and the soft keyboard. |
| **Release** | M | A release-signed APK per ABI on each GitHub release. `build.sh --sign` makes them and CI signs them on tags; left: the real key in CI's secrets and the first release. Stores (above) after that. |

After that: Android TV, picture-in-picture, background audio.

## Testing

- **Emulator, on Windows:** the SDK's emulator, WHPX-accelerated on this machine, runs an x86_64 image at full speed. The AVD `tabbyfin` is a Pixel 7 on API 36 (`system-images;android-36;google_apis;x86_64`), and starts headless, drawing in software (SwiftShader, which still offers Vulkan and GLES):

  ```sh
  emulator -avd tabbyfin -no-window -no-audio -no-boot-anim -gpu swiftshader_indirect
  ```

  It takes about two minutes to boot: `adb wait-for-device` waits for it, then `adb shell getprop sys.boot_completed` reads 1 once the launcher is up. Drive it with `adb shell input` (taps, swipes, text) and take screenshots with `adb exec-out screencap -p`. It's good for the app starting, sign-in and the touch layout, not for judging video. It takes 2-3 GB, so don't run it during a big cargo build, and stop it with `adb emu kill`. `ANDROID_HOME` and the SDK's `platform-tools`, `emulator` and `cmdline-tools/latest/bin` are on the user `PATH`; recreate the AVD with `avdmanager create avd -n tabbyfin -k "system-images;android-36;google_apis;x86_64" -d pixel_7`. `sdkmanager` and `avdmanager` need Java 17 or newer, and the default `java` here is 8, so set `JAVA_HOME` to a 17+ JDK when running them (build.sh does this itself from `JAVA_HOME`). (On Linux, KVM plays the same part, and the user needs to be in the `kvm` group.)
- **Real phone, over Wi-Fi:** the phone's *Wireless debugging* (Developer options), paired from the same machine with `adb pair` and `adb connect`. This is where playback, the video spike, battery, rotation and the real soft keyboard get tested.
- The UI tests (`ui_tests/`) keep running on the desktop: Rune driven headless through its runtime; `ui_tests/touch.rs` turns touch on in a phone-sized harness for the phone layout.
- `TESTING.md` has an Android section for what only a phone can show.

## Risks

- **Text input:** the platform is Rune's `RuneInputConnection` now; what remains is verifying each keyboard's behaviour against it (the old GameTextInput workarounds are gone with GameActivity, for better and worse), and the fieldKind → `InputMode` mapping staying right as fields change.
- **Composition:** the video SurfaceView under a translucent, media-overlay RuneView is the same arrangement as under GameActivity's surface, but Rune owns the surface lifecycle now; a second surface trip (background, rotation) is the thing to re-verify on a phone.
- **The touch layout touches nearly every page.** It's the largest part of the work.
- **Build memory:** Android builds are extra cargo builds on a machine that's already building the desktop app; run one at a time.