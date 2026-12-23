# The Android app

Compose over the Rust core (`crates/android-bridge`). How it's put together and how a page is
written: `docs/android-shell.md`. This is how it's built.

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

Needed once online: Compose, Coil and Media3's session library. After that `--offline` works.

After changing the bridge's exports, write the Kotlin bindings again (section 1's library has to be
rebuilt too):

```sh
cargo +1.99.0 build -p tabbyfin-android-bridge
cargo +1.99.0 run -p tabbyfin-android-bridge --bin uniffi-bindgen -- \
  target/debug/tabbyfin_android_bridge.dll crates/android-bridge/bindings/kotlin
```

## 4. Not proven yet

- No physical phone has run it, only the shared `pixel` emulator (API 36, x86_64).
- API 26–33: the bindings use `SystemCleaner` from 34 and JNA's cleaner below, which no run has
  exercised.
