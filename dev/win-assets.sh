#!/usr/bin/env bash
# Puts the Windows runtime libraries next to the built exe, so `cargo run` and `mise run run`
# play video: libmpv (packaging/mpv.lock) and ANGLE (packaging/angle.lock). `mise run run` runs
# it first, so a fresh worktree gets them without a thought; anywhere but Windows it does
# nothing.
#
#   bash dev/win-assets.sh        # into target/debug and target/release
#
# The downloads are cached (packaging/download.sh), so a second worktree fills its target/
# without fetching them again. Anything already there is left alone: delete libEGL.dll from a
# target folder to try the WGL path instead of ANGLE.
set -euo pipefail

case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) ;;
  *) exit 0 ;;
esac

root="$(cd "$(dirname "$0")/.." && pwd)"

# Nothing there yet: fill the folder the first build will put the exe in.
[[ -d "$root/target/debug" || -d "$root/target/release" ]] || mkdir -p "$root/target/debug"

for profile in debug release; do
  dest="$root/target/$profile"
  [[ -d "$dest" ]] || continue
  [[ -f "$dest/libmpv-2.dll" ]] || "$root/packaging/fetch-libmpv.sh" windows-x86_64 "$dest"
  # ANGLE too, unless its DLLs are already there: deleting libEGL.dll is how the WGL path gets
  # tried instead, and that mustn't be undone.
  if [[ ! -f "$dest/libEGL.dll" && ! -f "$dest/libGLESv2.dll" ]]; then
    "$root/packaging/fetch-angle.sh" "$dest"
  fi
done
