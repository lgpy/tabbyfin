# android/ — minimal offline Gradle host for the `tabbyfin-android-bridge` UniFFI cdylib

A minimal Android app slice (sign-in screen + saved-session restore + cancel /
overlap exposure) that hosts the Rust `tabbyfin-android-bridge` cdylib through
its checked-in UniFFI Kotlin bindings.
**Fully offline**: every coordinate is already in this machine's caches; build
with `--offline` everywhere. No emulator run is claimed by this slice.

```
android/
├── settings.gradle.kts          AGP 9.5.0 (built-in Kotlin; no external Kotlin plugin)
├── build.gradle.kts
├── gradle.properties
├── local.properties             NOT committed (machine-specific sdk.dir)
├── tooling/
│   └── fluent_strings.py        host-only Fluent -> strings.xml generator (+ --check)
└── app/
    ├── build.gradle.kts         compileSdk 36, minSdk 26, targetSdk 36, Java 17
    └── src/main/
        ├── AndroidManifest.xml  INTERNET, usesCleartextTraffic, allowBackup=false
        ├── java/io/github/lgpy/tabbyfin/bridge/NdkContext.kt   JNI init contract
        ├── java/io/github/lgpy/tabbyfin/slice/                 TabbyfinApp, MainActivity,
        │                                                      SavedAccountStore
        ├── java/io/github/lgpy/tabbyfin/slice/StringArgs.kt    GENERATED (do not edit)
        ├── res/values/strings.xml                              GENERATED (en)
        ├── res/values-es/strings.xml                           GENERATED
        ├── res/values-pt-rPT/strings.xml                       GENERATED
        └── jniLibs/<abi>/libtabbyfin_android_bridge.so         NOT committed (built below)
```

The UniFFI bindings themselves are **not copied**: `app/build.gradle.kts` adds
`../../crates/android-bridge/bindings/kotlin` as a source directory, so the
Rust-side freshness test (`crates/android-bridge/tests/bindings_freshness.rs`)
remains the single source of truth. Do not edit the bindings.

## 1. Build the native library (both ABIs) — host, offline

From the repository root (Git Bash). `RUSTUP_TOOLCHAIN=1.99.0` is required:
cargo-ndk shells out to `cargo` from `PATH`, and only toolchain 1.99.0 has
**both** Android targets installed (stable 1.100.1 has only aarch64-linux-android,
so the x86_64 emulator build would fail without the pin).

```sh
RUSTUP_TOOLCHAIN=1.99.0 CARGO_BUILD_JOBS=2 RUST_MIN_STACK=67108864 \
  cargo +1.99.0 ndk -t arm64-v8a -t x86_64 --platform 26 \
  -o android/app/src/main/jniLibs build --offline -p tabbyfin-android-bridge
```

`-o android/app/src/main/jniLibs` is the copy step: cargo-ndk places each
built `libtabbyfin_android_bridge.so` under `jniLibs/<abi>/` (gitignored).
The soname matches `uniffi.toml` `cdylib_name`, the bindings'
`findLibraryName()` and `NdkContext`'s `System.loadLibrary` — all
`tabbyfin_android_bridge`. `arm64-v8a` is for physical devices, `x86_64` for
the shared `pixel` emulator AVD.

## 2. Generate the string resources — host, offline, byte-reproducible

docs/RUNE_PORT.md mandates generated resources ("Keep Fluent as source
initially; core returns message IDs/args and Kotlin resources are generated").
The generator is a host-only Python port of the spike generator's approach
(refs/vibe/reaped/fluent-kotlin-spike-prep-14f08132265a) — Python, not Rust,
so this slice adds **zero** Rust changes (a Rust generator bin would need a
workspace `Cargo.toml` edit and a `Cargo.lock` rewrite, both forbidden by the
Flatpak gate).

```sh
python android/tooling/fluent_strings.py           # regenerate in place
python android/tooling/fluent_strings.py --check   # freshness: byte-compare, exit 1 on drift
```

Reads `crates/i18n/i18n/{en,es,pt-PT}/tabbyfin.ftl` (888 ids each) and emits
`res/values{,-es,-pt-rPT}/strings.xml` plus `StringArgs.kt` (Fluent message id
-> format-arg names in positional order, used to render
`BridgeException.Coded.messageId` + `args`). Mappings: id `a-b` -> resource
`a_b`; `{ $x }` -> positional `%N$s`; literal `%` -> `%%` (or
`formatted="false"` when the string has no args); `'` -> `\'`.

Deliberate skips (printed as warnings on every run):
- `player-info-reason` — identifier select, not representable in strings.xml.
- `player-info-channel-count` — kind conflict across locales (plain string in
  en, plural select in es/pt-PT); Android resources cannot express per-locale
  structure, so it is skipped in ALL locales until the catalogs agree.

The generator hard-fails on any Fluent construct outside the verified subset
(terms, attributes, references, `NUMBER()`, nested selects, multiline text) so
catalog evolution cannot silently produce wrong output, and it skips any id
whose kind or argument order differs across locales (the single generated
`StringArgs` map is only valid while all locales agree).

## 3. Build the APK — offline

From `android/` (Git Bash). `gradle` is not on the plain `PATH`; use the mise
install (9.8.2) or the cached wrapper distribution (9.9.1) directly, always
with `--offline --no-daemon`, and a JDK 17+ `JAVA_HOME` (the default `java`
on this machine is 8):

```sh
cd android
JAVA_HOME="C:/Program Files/Microsoft/jdk-21.0.11.10-hotspot" \
PATH="/c/Users/lgpy/AppData/Local/mise/installs/gradle/9.8.2/gradle-9.8.2/bin:$PATH" \
  gradle --offline --no-daemon :app:assembleDebug
# APK: app/build/outputs/apk/debug/app-debug.apk
```

`local.properties` (gitignored) points `sdk.dir` at the Android SDK; the
`ANDROID_HOME` environment variable works too.

### Exact versions and where each was found in the cache

| Coordinate | Version | Cache location |
|---|---|---|
| Android Gradle Plugin | 9.5.0 | `~/.gradle/caches/modules-2/files-2.1/com.android.tools.build/gradle/9.5.0` (+ marker `com.android.application.gradle.plugin/9.5.0`) |
| Gradle | 9.8.2 (mise) / 9.9.1 (wrapper dist) | `~/AppData/Local/mise/installs/gradle/9.8.2`, `~/.gradle/wrapper/dists/gradle-9.9.1-bin/` |
| Kotlin | built into AGP 9.5.0 (stdlib 2.2.20) | `~/.gradle/caches/modules-2/files-2.1/org.jetbrains.kotlin/kotlin-stdlib/2.2.20` |
| JNA | 5.19.1 **@aar** (the plain jar will NOT work on Android) | `~/.gradle/caches/modules-2/files-2.1/net.java.dev.jna/jna/5.19.1/*/jna-5.19.1.aar` |
| kotlinx-coroutines-android | 1.11.0 | `~/.gradle/caches/modules-2/files-2.1/org.jetbrains.kotlinx/kotlinx-coroutines-android/1.11.0` |
| androidx.annotation | 1.9.1 | `~/.gradle/caches/modules-2/files-2.1/androidx.annotation/annotation{,-jvm}/1.9.1` |
| SDK platform / build-tools / NDK | 36 / 36.0.0+36.1.0 / 29.0.14206865 | `~/AppData/Local/Android/Sdk/{platforms/android-36,build-tools,ndk}` |
| Rust toolchain + targets | 1.99.0, aarch64+x86_64-linux-android | `rustup toolchain list`, `rustup target list --installed --toolchain 1.99.0` |
| cargo-ndk | 4.1.2 | `cargo ndk --version` |

If any coordinate is NOT in the cache, STOP — do not fetch; report the exact
missing coordinate. Version drift outside this table means a network fetch.

## 4. Boundaries of this slice (honest limits)

- **Emulator only.** Sign-in, restore on cold launch, cancel (sign-in and
  restore) and supersession were run on the shared `pixel` AVD (API 36) against
  the kiri dev server; see docs/RUNE_PORT.md. No physical device has run it.
- **minSdk 26–33 JNA Cleaner path unproven**: the bindings use
  `android.system.SystemCleaner` on API >= 34 and fall back to
  `com.sun.jna.internal.Cleaner` below; every spike run was API 36. API 26–33
  devices exercise the unproven fallback.
- Sign-in + restore only: no browse, playback, settings, account picker, or
  sign-out UI. Rotation recreates the Activity (in-flight requests are
  cancelled via `cancelRequest` in `onDestroy`; production handles
  `configChanges` differently).
- **Restore policy** (mirrors egui `finish_restore`, crates/app/src/app.rs):
  the SavedAccount metadata (never a token — the bridge owns the credential
  store) is persisted after a successful sign-in and after a successful
  restore; on cold launch `restoreSession` runs before the sign-in form is
  shown. `Restored` -> signed-in state; `MissingToken` -> prefilled sign-in
  with NO error message (core's `core_error()` is `None` for it, so egui
  renders none either); `Expired`/`Unreachable`/`Failed` -> prefilled sign-in
  with the coded message, account record kept. **Token removal on `Expired`
  is not possible from this shell yet** (no `forget_account` bridge export;
  the bridge does not delete the token either), so an expired token is
  re-tried on every cold launch until a fresh sign-in overwrites it.
- **Overlap UX choice**: SIGN IN stays enabled while a sign-in is in flight
  (each tap a fresh requestId) so the bridge's slot supersession is
  exercisable from the UI — the older request completes coded `superseded`
  and only the newer commits. This is a verification-slice choice, not
  production UX; a production screen would disable the button during flight
  or gate overlap behind a debug affordance. Completions are fenced by
  request id (monotonic), so a stale request can never overwrite a newer
  result on screen.
- **Cancel** cancels every in-flight request (same pattern as `onDestroy`);
  each completes with the coded `cancelled` error, rendered like any coded
  error.
- **Log lines** (tag `TabbyfinSlice`) exist so emulator verification can
  prove `restoreSession`/cancel/supersession actually ran; they carry only
  request ids and static machine codes/outcome labels — never tokens,
  passwords, account keys or urls.
- `tr()` looks resources up by name via `Resources.getIdentifier` (reflection);
  a later slice can generate direct `R` references instead.
- Plural calling convention (quantity arg + format args, see
  `StringArgs.pluralSelector`) is generated but not yet exercised by any screen.
- The app label "Tabbyfin" is a hardcoded proper noun, as in production
  `packaging/android`; every other user-visible string is generated. The one
  catalog id added by this slice is `login-restoring` (the in-flight restore
  message; no existing id expressed it), added to all three Fluent catalogs
  and regenerated.
