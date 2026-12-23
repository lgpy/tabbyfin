#!/usr/bin/env bash
# Packages a release build for one target into <out-dir> (default: dist/).
# Run `cargo build --release --locked -p tabbyfin-rune-shell --target <target>` first. To package the
# egui app instead (the way back, for one release), build `-p tabbyfin` and set TABBYFIN_SHELL=egui.
#
#   linux   (x86_64-unknown-linux-gnu): .tar.gz and .deb (needs cargo-deb), which use the system
#           libmpv. The AppImage is built separately, in Ubuntu 22.04 (appimage-docker.sh).
#   windows (x86_64-pc-windows-msvc):   .zip with libmpv-2.dll and ANGLE next to tabbyfin.exe, and
#           an installer from the same files when Inno Setup's ISCC is found (on the PATH, in
#           its default folder, or $ISCC)
#   macos   (aarch64/x86_64-apple-darwin): .zip of tabbyfin.app, ad-hoc signed; needs Homebrew's
#           libmpv (brew install mpv) until libmpv is bundled
set -euo pipefail

target="$1"
out="${2:-dist}"
root="$(cd "$(dirname "$0")/.." && pwd)"
packaging="$root/packaging"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n1)"
bin_dir="$root/target/$target/release"
case "${TABBYFIN_SHELL:-rune}" in
  rune) package=tabbyfin-rune-shell bin=tabbyfin ;;
  egui) package=tabbyfin bin=tabbyfin-egui ;;
  *)
    echo "TABBYFIN_SHELL is rune or egui, not $TABBYFIN_SHELL" >&2
    exit 1
    ;;
esac

mkdir -p "$out"
out="$(cd "$out" && pwd)"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

case "$target" in
  x86_64-unknown-linux-gnu)
    name="tabbyfin-$version-linux-x86_64"
    mkdir -p "$stage/$name"
    cp "$bin_dir/$bin" "$stage/$name/tabbyfin"
    cp "$packaging/tabbyfin.desktop" "$packaging/tabbyfin.png" "$packaging/THIRD_PARTY.md" \
      "$root/LICENSE" "$stage/$name/"
    # The embedded fonts' licences (THIRD_PARTY.md lists them).
    cp -r "$packaging/licenses" "$stage/$name/"
    tar -C "$stage" -czf "$out/$name.tar.gz" "$name"
    (cd "$root" && cargo deb -p "$package" --target "$target" --no-build --output "$out/")
    ;;

  x86_64-pc-windows-msvc)
    name="tabbyfin-$version-windows-x86_64"
    mkdir -p "$stage/$name"
    cp "$bin_dir/$bin.exe" "$stage/$name/tabbyfin.exe"
    cp "$packaging/THIRD_PARTY.md" "$root/LICENSE" "$stage/$name/"
    cp -r "$packaging/licenses" "$stage/$name/"
    "$packaging/fetch-libmpv.sh" windows-x86_64 "$stage/$name"
    "$packaging/fetch-angle.sh" "$stage/$name"
    if command -v 7z >/dev/null; then
      (cd "$stage" && 7z a -tzip "$out/$name.zip" "$name" >/dev/null)
    else
      (cd "$stage" && zip -qr "$out/$name.zip" "$name")
    fi
    "$packaging/installer.sh" "$version" "$stage/$name" "$out"
    ;;

  aarch64-apple-darwin | x86_64-apple-darwin)
    arch="${target%%-*}"
    app="$stage/tabbyfin.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp "$bin_dir/$bin" "$app/Contents/MacOS/tabbyfin"
    sed "s/@VERSION@/$version/g" "$packaging/Info.plist" > "$app/Contents/Info.plist"
    cp "$packaging/THIRD_PARTY.md" "$root/LICENSE" "$app/Contents/Resources/"
    cp -R "$packaging/licenses" "$app/Contents/Resources/"
    # The icon, from the 512 px PNG (so no 512@2x).
    iconset="$stage/tabbyfin.iconset"
    mkdir -p "$iconset"
    for size in 16 32 128 256 512; do
      sips -z "$size" "$size" "$packaging/tabbyfin.png" --out "$iconset/icon_${size}x${size}.png" >/dev/null
      if [ "$size" -lt 512 ]; then
        sips -z $((size * 2)) $((size * 2)) "$packaging/tabbyfin.png" \
          --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
      fi
    done
    iconutil -c icns "$iconset" -o "$app/Contents/Resources/tabbyfin.icns"
    # Ad-hoc signature only: not notarized, so Gatekeeper asks before the first launch.
    codesign --force --deep --sign - "$app"
    ditto -c -k --keepParent "$app" "$out/tabbyfin-$version-macos-$arch.zip"
    ;;

  *)
    echo "unsupported target: $target" >&2
    exit 1
    ;;
esac
ls -l "$out"
