# The Android app

Compose over the Rust core (`crates/android-bridge`). How it's put together and how a page is
written: `docs/android-shell.md`. This is how it's built.

## The APK

```sh
bash packaging/android/build.sh                  # a debug APK with every ABI
bash packaging/android/build.sh --abi x86_64     # only the emulator's
bash packaging/android/install.sh                # the connected device's ABI, installed and started
bash packaging/android/build.sh --unsigned       # release APKs, one per ABI, for --sign-only to sign
```

The script builds the Rust library for each ABI, puts mpv's libraries beside it (they're
downloaded once, pinned in `packaging/android/mpv-android.lock`) and runs Gradle. The APKs are in
`android/app/build/outputs/apk/`. Its header has the rest, signing included. It needs `ANDROID_HOME`
with NDK 29.0.14206865, and the tools `mise install` sets up.

It has the id of the app before it (0.4.0 and older), and reads the same files, so it installs over that
one and keeps the settings, downloads and accounts. The APKs have to be signed with the same key, and
Android refuses a lower version code.

A phone with a release on it refuses a debug build over it. `ORG_GRADLE_PROJECT_idSuffix=.next` in the
environment gives the debug build an id of its own, so it installs beside the release with its own data.

## What's generated

Never edit these by hand:

- **The bindings** (`crates/android-bridge/bindings/kotlin`), after changing one of the bridge's
  exports. `tests/bindings_freshness.rs` fails when they're stale.

  ```sh
  cargo build -p tabbyfin-android-bridge
  cargo run -p tabbyfin-android-bridge --bin uniffi-bindgen -- \
    target/debug/tabbyfin_android_bridge.dll crates/android-bridge/bindings/kotlin
  ```

  (`libtabbyfin_android_bridge.so` on Linux, `.dylib` on macOS.)

- **The words** (`res/values*/strings.xml` and `StringArgs.kt`), from the Fluent catalogs. The
  script says what it leaves out: `player-info-reason` and `player-info-channel-count`, which
  Android's resources can't express.

  ```sh
  python android/tooling/fluent_strings.py           # --check only compares
  ```

- **The icons** (`ui/Icons.kt`), by `python dev/rune_icons.py`.

## Only Kotlin changed

With the native library built once, Gradle alone is quicker. From `android/`, with a JDK 17 or newer:

```sh
gradle :app:assembleDebug
```

JNA has to be the `@aar`: the plain jar has no Android library in it.

## Not tried yet

- A tablet or a television: the `pixel` emulator (API 36, x86_64) has stood in for both.
- `armeabi-v7a`, the 32-bit build many televisions need, on anything.
- API 26 to 33, where the bindings clean up through JNA instead of `SystemCleaner`.
