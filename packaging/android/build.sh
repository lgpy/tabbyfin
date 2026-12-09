#!/usr/bin/env bash
# Builds the Android APKs without Gradle: the Rust app as libtabbyfin.so for each ABI, then
# Rune's Kotlin host and this project's Kotlin/Java around it, dexed with d8 and packed with
# aapt2/zipalign/apksigner from the SDK's build-tools (docs/android.md).
#   bash packaging/android/build.sh [--release | --sign | --unsigned | --sign-only] [--abi arm64-v8a|x86_64]...
# - Debug by default: one debug-signed APK with every ABI built.
# - `--release` builds the library in release, still in a debug-signed APK, so it installs over
#   a debug build (CI's APK on every push).
# - `--sign` is the release itself: the library in release and a release-signed APK per ABI
#   (build/outputs/apk/release/). It needs the key in TABBYFIN_KEYSTORE (the file),
#   TABBYFIN_KEYSTORE_PASSWORD, TABBYFIN_KEY_ALIAS and TABBYFIN_KEY_PASSWORD. It is
#   `--unsigned` then `--sign-only`, which CI runs as two steps so that only the second one
#   has the key in its environment:
#   - `--unsigned` builds the library and APKs per ABI without any key, and never reads one.
#   - `--sign-only` zipaligns and signs those APKs (no cargo, no Java compilation beyond the
#     signer), leaving build/outputs/apk/release/*.apk.
# Needs ANDROID_HOME (the SDK, with the NDK below), the mise tools (Rust's Android targets,
# cargo-ndk, a JDK 17+) and, on PATH or from the downloads below, the pinned Java
# dependencies: Media3 (Google Maven), Jellyfin's ffmpeg decoder (Maven Central), Guava and
# the Kotlin compiler + stdlib (Maven Central). mpv's libraries come from mpv-android.lock
# as before. Rune's Kotlin host sources come from the `rune` git checkout cargo fetched
# (`RUNE_ANDROID_SRC` overrides where they are read from).
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
android="$root/packaging/android"
out="$android/build"
work="$root/target/android/tabbyfin"
deps="$root/target/android-deps"
ndk_version=29.0.14206865

profile=debug
build=1
sign=
release_apk=
abis=()
while [ $# -gt 0 ]; do
    case "$1" in
        --release) profile=release ;;
        --sign) profile=release; release_apk=1; sign=1 ;;
        --unsigned) profile=release; release_apk=1 ;;
        --sign-only) profile=release; release_apk=1; sign=1; build= ;;
        --abi) abis+=("$2"); shift ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
    shift
done
[ ${#abis[@]} -gt 0 ] || abis=(arm64-v8a x86_64)

: "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
if [ -n "$sign" ]; then
    for var in TABBYFIN_KEYSTORE TABBYFIN_KEYSTORE_PASSWORD TABBYFIN_KEY_ALIAS TABBYFIN_KEY_PASSWORD; do
        [ -n "${!var:-}" ] || { echo "--sign needs $var" >&2; exit 2; }
    done
    [ -f "$TABBYFIN_KEYSTORE" ] || { echo "no keystore at $TABBYFIN_KEYSTORE" >&2; exit 2; }
fi
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/$ndk_version}"

# Newest platform and build-tools win, as sdkmanager installs them.
platform_dir="$(ls -1d "$ANDROID_HOME"/platforms/android-* 2>/dev/null | sort -V | tail -n 1)"
build_tools="$(ls -1d "$ANDROID_HOME"/build-tools/*/ 2>/dev/null | sort -V | tail -n 1)"
[ -n "$platform_dir" ] && [ -f "$platform_dir/android.jar" ] || { echo "no Android platform under $ANDROID_HOME/platforms" >&2; exit 1; }
[ -n "$build_tools" ] || { echo "no build-tools under $ANDROID_HOME/build-tools" >&2; exit 1; }
build_tools="${build_tools%/}"
android_jar="$platform_dir/android.jar"

# A JDK 17+ for javac, the Kotlin compiler, d8 and the signer: JAVA_HOME's when it has one.
java_bin=java
keytool_bin=keytool
if [ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/java" ]; then
    java_bin="$JAVA_HOME/bin/java"
    keytool_bin="$JAVA_HOME/bin/keytool"
fi
# d8, javac and the Kotlin compiler all need a current JDK; the default `java` on this
# machine is 8, which would fail obscurely, so say so plainly (mise's java, or CI's
# setup-java, provides it).
java_major="$("$java_bin" -version 2>&1 | sed -n 's/.*version "\([0-9][0-9]*\).*/\1/p' | head -n 1)"
if [ -z "$java_major" ] || [ "$java_major" -lt 17 ]; then
    echo "need JDK 17 or newer on PATH or in JAVA_HOME (found: $("$java_bin" -version 2>&1 | head -n 1))" >&2
    exit 1
fi

# Paths for the JVM tools: on a Windows host (Git Bash driving the JDK), POSIX paths do not
# survive into a JVM argument, so they are converted; classpaths join with ';' there.
case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) windows_host=1 ;;
    *) windows_host= ;;
esac
W() {
    if [ -n "$windows_host" ] && command -v cygpath >/dev/null 2>&1; then
        cygpath -m "$1"
    else
        printf '%s' "$1"
    fi
}
if [ -n "$windows_host" ]; then path_sep=';'; else path_sep=':'; fi
join_cp() {
    local out="" p
    for p in "$@"; do
        out="${out:+$out$path_sep}$(W "$p")"
    done
    printf '%s' "$out"
}
aapt2="$build_tools/aapt2"
[ -f "$aapt2" ] || aapt2="$build_tools/aapt2.exe"
zipalign="$build_tools/zipalign"
[ -f "$zipalign" ] || zipalign="$build_tools/zipalign.exe"

# The workspace version, for the APKs' versionName/versionCode (0.3.0 -> 3000, plus the
# ABI's digit on release APKs, as Gradle's splits had it).
version="$(grep -m1 '^version = "' "$root/Cargo.toml" | sed 's/.*"\([^"]*\)".*/\1/')"
[ -n "$version" ] || { echo "no workspace version in $root/Cargo.toml" >&2; exit 1; }
IFS=. read -r vmajor vminor vpatch <<<"$version"
version_base=$((vmajor * 10000 + vminor * 100 + vpatch))
abi_digit() {
    case "$1" in
        arm64-v8a) echo 1 ;;
        x86_64) echo 2 ;;
        *) echo 0 ;;
    esac
}

# Signs the unsigned release APKs in $out/outputs/apk/release with apksigner. The key stays
# out of everything else: passwords reach apksigner by environment variable name.
sign_apks() {
    local dir="$out/outputs/apk/release" apk aligned signed
    shopt -s nullglob
    local unsigned=("$dir"/*-unsigned.apk)
    [ ${#unsigned[@]} -gt 0 ] || { echo "no unsigned APKs in $dir (run --unsigned first)" >&2; exit 1; }
    for apk in "${unsigned[@]}"; do
        aligned="$apk.aligned"
        signed="${apk%-unsigned.apk}.apk"
        "$zipalign" -f -p 4 "$apk" "$aligned"
        "$java_bin" -jar "$(W "$build_tools/lib/apksigner.jar")" sign \
            --ks "$(W "$TABBYFIN_KEYSTORE")" --ks-key-alias "$TABBYFIN_KEY_ALIAS" \
            --ks-pass env:TABBYFIN_KEYSTORE_PASSWORD --key-pass env:TABBYFIN_KEY_PASSWORD \
            --out "$(W "$signed")" "$(W "$aligned")"
        "$java_bin" -jar "$(W "$build_tools/lib/apksigner.jar")" verify "$(W "$signed")" >/dev/null
        rm -f "$aligned" "$apk" "$signed.idsig"
        echo "$signed"
    done
}

if [ -z "$build" ]; then
    sign_apks
    exit 0
fi

# --- Pinned Java dependencies, fetched once into target/android-deps ---------------------
mkdir -p "$deps"
fetch() {
    # fetch <url> <dest>
    if [ ! -s "$2" ]; then
        echo "fetching $1"
        curl -fL --retry 3 -o "$2.tmp" "$1"
        mv "$2.tmp" "$2"
    fi
}
# The classes.jar of an AAR, extracted once.
aar_classes() {
    # aar_classes <aar> <dest jar>
    if [ ! -s "$2" ]; then
        unzip -p "$1" classes.jar > "$2.tmp"
        mv "$2.tmp" "$2"
    fi
}

google_maven="https://dl.google.com/dl/android/maven2"
central="https://repo1.maven.org/maven2"
media3_version=1.8.0
media3_jars=()
for module in media3-common media3-container media3-database media3-datasource \
              media3-decoder media3-extractor media3-exoplayer media3-exoplayer-hls; do
    fetch "$google_maven/androidx/media3/$module/$media3_version/$module-$media3_version.aar" \
          "$deps/$module-$media3_version.aar"
    aar_classes "$deps/$module-$media3_version.aar" "$deps/$module-$media3_version.jar"
    media3_jars+=("$deps/$module-$media3_version.jar")
done
# Jellyfin's ffmpeg audio decoders for Media3 (DTS, TrueHD.), as Findroid uses it; the
# version matches Media3's. Its AAR also carries the native decoders per ABI.
ffmpeg_version="1.8.0+1"
fetch "$central/org/jellyfin/media3/media3-ffmpeg-decoder/$ffmpeg_version/media3-ffmpeg-decoder-$ffmpeg_version.aar" \
      "$deps/media3-ffmpeg-decoder-$ffmpeg_version.aar"
aar_classes "$deps/media3-ffmpeg-decoder-$ffmpeg_version.aar" "$deps/media3-ffmpeg-decoder-$ffmpeg_version.jar"
media3_jars+=("$deps/media3-ffmpeg-decoder-$ffmpeg_version.jar")

# The rest of the runtime closure of the above (the POMs' compile/runtime dependencies that
# the dexed classes actually reference).
support_jars=()
fetch_jar() {
    # fetch_jar <url> <file name>
    fetch "$1" "$deps/$2"
    support_jars+=("$deps/$2")
}
fetch "$google_maven/androidx/core/core/1.8.0/core-1.8.0.aar" "$deps/core-1.8.0.aar"
aar_classes "$deps/core-1.8.0.aar" "$deps/core-1.8.0.jar"
support_jars+=("$deps/core-1.8.0.jar")
fetch_jar "$google_maven/androidx/annotation/annotation/1.6.0/annotation-1.6.0.jar" "annotation-1.6.0.jar"
fetch "$google_maven/androidx/annotation/annotation-experimental/1.3.1/annotation-experimental-1.3.1.aar" "$deps/annotation-experimental-1.3.1.aar"
aar_classes "$deps/annotation-experimental-1.3.1.aar" "$deps/annotation-experimental-1.3.1.jar"
support_jars+=("$deps/annotation-experimental-1.3.1.jar")
fetch_jar "$google_maven/androidx/collection/collection/1.2.0/collection-1.2.0.jar" "collection-1.2.0.jar"
fetch "$google_maven/androidx/exifinterface/exifinterface/1.3.6/exifinterface-1.3.6.aar" "$deps/exifinterface-1.3.6.aar"
aar_classes "$deps/exifinterface-1.3.6.aar" "$deps/exifinterface-1.3.6.jar"
support_jars+=("$deps/exifinterface-1.3.6.jar")
fetch_jar "$central/com/google/guava/guava/33.3.1-android/guava-33.3.1-android.jar" "guava-33.3.1-android.jar"
fetch_jar "$central/com/google/guava/listenablefuture/9999.0-empty-to-avoid-conflict-with-guava/listenablefuture-9999.0-empty-to-avoid-conflict-with-guava.jar" "listenablefuture.jar"
fetch_jar "$central/com/google/code/findbugs/jsr305/3.0.2/jsr305-3.0.2.jar" "jsr305-3.0.2.jar"
fetch_jar "$central/com/google/errorprone/error_prone_annotations/2.27.1/error_prone_annotations-2.27.1.jar" "error_prone_annotations-2.27.1.jar"
fetch_jar "$central/com/google/j2objc/j2objc-annotations/3.0.0/j2objc-annotations-3.0.0.jar" "j2objc-annotations-3.0.0.jar"
fetch_jar "$central/org/checkerframework/checker-qual/3.42.0/checker-qual-3.42.0.jar" "checker-qual-3.42.0.jar"
kotlin_version=2.1.21
fetch_jar "$central/org/jetbrains/kotlin/kotlin-stdlib/$kotlin_version/kotlin-stdlib-$kotlin_version.jar" "kotlin-stdlib-$kotlin_version.jar"
fetch_jar "$central/org/jetbrains/annotations/23.0.0/annotations-23.0.0.jar" "annotations-23.0.0.jar"
jetbrains_annotations="$deps/annotations-23.0.0.jar"
kotlin_stdlib="$deps/kotlin-stdlib-$kotlin_version.jar"
fetch "$central/org/jetbrains/kotlin/kotlin-compiler-embeddable/$kotlin_version/kotlin-compiler-embeddable-$kotlin_version.jar" \
      "$deps/kotlin-compiler-embeddable-$kotlin_version.jar"
kotlin_compiler="$deps/kotlin-compiler-embeddable-$kotlin_version.jar"
# The embeddable compiler's own runtime companions (it calls into both off its classpath).
fetch "$central/org/jetbrains/kotlinx/kotlinx-coroutines-core-jvm/1.8.1/kotlinx-coroutines-core-jvm-1.8.1.jar" \
      "$deps/kotlinx-coroutines-core-jvm-1.8.1.jar"
kotlin_coroutines="$deps/kotlinx-coroutines-core-jvm-1.8.1.jar"
fetch "$central/org/jetbrains/intellij/deps/trove4j/1.0.20200330/trove4j-1.0.20200330.jar" \
      "$deps/trove4j-1.0.20200330.jar"
kotlin_trove="$deps/trove4j-1.0.20200330.jar"

# --- The Rust library, per ABI ------------------------------------------------------------
rm -rf "$work/jni"
mkdir -p "$work/jni"
cargo_args=(-o "$work/jni")
for abi in "${abis[@]}"; do cargo_args+=(-t "$abi"); done
release=()
[ "$profile" = release ] && release=(--release)
# Video spike: the dev aids are debug-only; keep them in an optimised build.
[ -n "${SPIKE_DEBUG_ASSERTIONS:-}" ] && export CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true
# A release's library without its symbol table: 12 MB less per ABI. Debug and `--release`
# builds keep it, for stack traces in logcat.
[ -n "$release_apk" ] && export CARGO_PROFILE_RELEASE_STRIP=symbols
# The library only, as a shared library: the crate's own `crate-type` stays rlib, so desktop
# builds don't link it twice.
(cd "$root" && cargo ndk "${cargo_args[@]}" rustc -p tabbyfin --lib --crate-type cdylib "${release[@]}")

# libmpv and its ffmpeg, from mpv-android's release (mpv-android.lock), beside our library.
source "$android/mpv-android.lock"
cache="$root/target/mpv-android"
mkdir -p "$cache"

# --- Resources and R ------------------------------------------------------------------------
rm -rf "$work/gen" "$work/classes" "$work/dex"
mkdir -p "$work/gen" "$work/classes/java" "$work/classes/kotlin" "$work/dex"
"$aapt2" compile --dir "$android/src/main/res" -o "$work/compiled.zip"
"$aapt2" link -I "$android_jar" --manifest "$android/src/main/AndroidManifest.xml" \
    --java "$(W "$work/gen")" -o "$work/base.apk" "$work/compiled.zip"

# --- Rune's Kotlin host + the app's Kotlin/Java ---------------------------------------------
# Rune's sources live in its git checkout (the `rune` dependency); cargo ndk above fetched it.
rune_src="${RUNE_ANDROID_SRC:-}"
if [ -z "$rune_src" ]; then
    for d in "${CARGO_HOME:-$HOME/.cargo}"/git/checkouts/rune-*/*/crates/rune/android/src/main/java; do
        [ -f "$d/dev/rune/RuneView.kt" ] && rune_src="$d"
    done
fi
[ -n "$rune_src" ] && [ -f "$rune_src/dev/rune/RuneView.kt" ] || {
    echo "Rune's Android Kotlin sources not found: build once with cargo (so its git checkout" >&2
    echo "exists) or set RUNE_ANDROID_SRC to crates/rune/android/src/main/java in a Rune clone." >&2
    exit 1
}

app_java="$android/src/main/java/io/github/lgpy/tabbyfin"
javac_bin=javac
[ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/javac" ] && javac_bin="$JAVA_HOME/bin/javac"

# The Java that needs no Kotlin first (VideoSurface, Media3Bridge): MainActivity calls into it.
"$javac_bin" -source 17 -target 17 -cp "$(join_cp "$android_jar" "${media3_jars[@]}" "${support_jars[@]}")" \
    -d "$(W "$work/classes/java")" \
    "$(W "$app_java/VideoSurface.java")" "$(W "$app_java/Media3Bridge.java")" \
    "$(W "$work/gen/io/github/lgpy/tabbyfin/R.java")"

# All the Kotlin together: Rune's host and MainActivity, against the Java above.
kotlin_sources=()
for f in "$rune_src"/dev/rune/*.kt "$app_java/MainActivity.kt"; do
    kotlin_sources+=("$(W "$f")")
done
# The embeddable compiler runs against the stdlib too (its K2JVMCompiler main calls into it).
"$java_bin" -cp "$(join_cp "$kotlin_compiler" "$kotlin_stdlib" "$kotlin_coroutines" "$kotlin_trove" "$jetbrains_annotations")" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler \
    -no-stdlib -no-reflect \
    -cp "$(join_cp "$android_jar" "$work/classes/java" "$kotlin_stdlib")" \
    -jvm-target 11 -d "$(W "$work/classes/kotlin.jar")" "${kotlin_sources[@]}"

# DownloadService references MainActivity and R, so it compiles last.
"$javac_bin" -source 17 -target 17 -cp "$(join_cp "$android_jar" "$work/classes/java" "$work/classes/kotlin.jar" "$kotlin_stdlib")" \
    -d "$(W "$work/classes/java")" "$(W "$app_java/DownloadService.java")"

# --- Dex everything --------------------------------------------------------------------------
jar_bin=jar
[ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/jar" ] && jar_bin="$JAVA_HOME/bin/jar"
"$jar_bin" cf "$(W "$work/classes/java.jar")" -C "$(W "$work/classes/java")" .
d8_inputs=()
for jar in "$work/classes/java.jar" "$work/classes/kotlin.jar" "${media3_jars[@]}" "${support_jars[@]}"; do
    d8_inputs+=("$(W "$jar")")
done
"$java_bin" -cp "$(W "$build_tools/lib/d8.jar")" com.android.tools.r8.D8 \
    --lib "$(W "$android_jar")" --min-api 26 --output "$(W "$work/dex")" \
    "${d8_inputs[@]}"

# --- Assemble and sign the APKs -----------------------------------------------------------------
# The debug key: the standard one, so a debug APK installs over the previous debug build.
debug_keystore="${ANDROID_USER_HOME:-$HOME/.android}/debug.keystore"
mkdir -p "$(dirname "$debug_keystore")"
if [ ! -f "$debug_keystore" ]; then
    "$keytool_bin" -genkeypair -noprompt -keystore "$(W "$debug_keystore")" \
        -storepass android -keypass android -alias androiddebugkey -keyalg RSA \
        -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US" >/dev/null 2>&1
fi

# package_apk <versionCode> <output>: the aapt2 link output is the APK skeleton (resources
# and manifest), and the dex + libraries are zipped into it.
package_apk() {
    # package_apk <versionCode> <output> ; uses $work/stage-lib (lib/<abi>/*.so) prepared by the caller
    local code="$1" target="$2"
    rm -rf "$work/apkroot"
    mkdir -p "$work/apkroot"
    cp "$work/dex/classes.dex" "$work/apkroot/classes.dex"
    cp -r "$work/stage-lib" "$work/apkroot/lib"
    "$aapt2" link -I "$android_jar" --manifest "$android/src/main/AndroidManifest.xml" \
        --version-code "$code" --version-name "$version" --replace-version \
        -o "$(W "$target")" "$work/compiled.zip" >/dev/null
    # Added to the skeleton APK: the dex deflated, the libraries stored uncompressed —
    # with extractNativeLibs="false" they must be stored for the installer to page-align
    # and mmap them (zipalign, run by the signing steps, does the aligning). Python's
    # zipfile, present on the CI runners and with mise's python locally.
    python3 - "$target" "$work/apkroot" <<'PYEOF'
import os, sys, zipfile
target, root = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(target, "a", compression=zipfile.ZIP_DEFLATED) as z:
    for dirpath, _, files in os.walk(root):
        for name in files:
            full = os.path.join(dirpath, name)
            arc = os.path.relpath(full, root).replace(os.sep, "/")
            kind = zipfile.ZIP_STORED if arc.startswith("lib/") else zipfile.ZIP_DEFLATED
            z.write(full, arc, compress_type=kind)
PYEOF
}

mkdir -p "$work/stage-lib"
for abi in "${abis[@]}"; do
    mkdir -p "$work/stage-lib/$abi"
    cp "$work/jni/$abi/libtabbyfin.so" "$work/stage-lib/$abi/libtabbyfin.so"
    for entry in "${MPV_ANDROID_APKS[@]}"; do
        read -r lock_abi apk sha <<<"$entry"
        [ "$lock_abi" = "$abi" ] || continue
        bash "$root/packaging/download.sh" "$MPV_ANDROID_BASE_URL/$apk" "$sha" "$cache/$apk"
        unzip -o -q -j "$cache/$apk" "lib/$abi/*.so" -x "lib/$abi/libplayer.so" -d "$work/stage-lib/$abi"
    done
    # Jellyfin's ffmpeg decoder libraries ride in its AAR's jni/ tree.
    unzip -o -q -j "$deps/media3-ffmpeg-decoder-$ffmpeg_version.aar" "jni/$abi/*.so" -d "$work/stage-lib/$abi" || true
done

if [ -n "$release_apk" ]; then
    rm -rf "$out/outputs/apk/release"
    mkdir -p "$out/outputs/apk/release"
    for abi in "${abis[@]}"; do
        # One ABI per release APK: a phone needs only its own, and each is half the size.
        rm -rf "$work/stage-one"
        mkdir -p "$work/stage-one"
        cp -r "$work/stage-lib/$abi" "$work/stage-one/$abi"
        mv "$work/stage-lib" "$work/stage-all"
        mv "$work/stage-one" "$work/stage-lib"
        package_apk $((version_base * 10 + $(abi_digit "$abi"))) \
            "$out/outputs/apk/release/tabbyfin-$abi-release-unsigned.apk"
        mv "$work/stage-lib" "$work/stage-one"
        mv "$work/stage-all" "$work/stage-lib"
        rm -rf "$work/stage-one"
    done
    [ -z "$sign" ] || sign_apks
    find "$out/outputs/apk/release" -name '*.apk'
else
    mkdir -p "$out/outputs/apk/debug"
    debug_apk="$out/outputs/apk/debug/tabbyfin-debug.apk"
    # A debug APK ends in 0 (the release splits take 1 and 2).
    package_apk $((version_base * 10)) "$debug_apk"
    aligned="$debug_apk.aligned"
    "$zipalign" -f -p 4 "$debug_apk" "$aligned"
    "$java_bin" -jar "$(W "$build_tools/lib/apksigner.jar")" sign \
        --ks "$(W "$debug_keystore")" --ks-pass pass:android --key-pass pass:android \
        --ks-key-alias androiddebugkey --out "$(W "$debug_apk.signed")" "$(W "$aligned")"
    "$java_bin" -jar "$(W "$build_tools/lib/apksigner.jar")" verify "$(W "$debug_apk.signed")" >/dev/null
    mv "$debug_apk.signed" "$debug_apk"
    rm -f "$aligned" "$debug_apk.idsig"
    echo "$debug_apk"
fi