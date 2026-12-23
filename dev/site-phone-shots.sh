#!/usr/bin/env bash
# Retake the phone screenshots the website's hero shows (docs/screenshots/phone/, dark and
# light), from the installed Android app on the emulator, then the website's copies of them.
#
#   bash dev/site-phone-shots.sh
#
# Needs two things running first:
# - the demo library of dev/site-shots.sh on :8098, set up once by that script
#   (docker compose -f dev/compose.yaml --profile shots up -d jellyfin-shots);
# - the emulator with a debug build of the app on it (mise run android:install). It gets signed
#   in to that library, so start it with `-read-only`, which forgets everything when it stops, and
#   `-no-snapshot`, since after a restored snapshot the app can draw black:
#   emulator -avd pixel -read-only -no-snapshot -no-window -no-audio -gpu swiftshader_indirect
#
set -euo pipefail

cd "$(dirname -- "$0")/.."
# Git Bash would turn the device's paths into Windows ones.
export MSYS_NO_PATHCONV=1
app=io.github.lgpy.tabbyfin
# The film whose page is shown (`FEATURE` in site-shots.py).
feature="Big Buck Bunny"
case "$(adb shell getprop ro.hardware | tr -d '\r')" in
  ranchu | goldfish) ;;
  *) echo "adb sees no emulator, and this replaces the app's sign-in, so it won't run on a phone" >&2; exit 1 ;;
esac

read -r server user token < <(python -I -c "
import json, sys
ids = json.load(open(sys.argv[1]))
sys.stdout.write(' '.join(ids[key] for key in ('server', 'user', 'token')) + '\n')
" dev/.data/shots/ids.json)

# Writes standard input to a file of the app's.
put() { adb shell "run-as $app sh -c 'mkdir -p files/tokens && cat > files/$1'"; }

adb reverse tcp:8098 tcp:8098 > /dev/null
account="url = \"http://localhost:8098\"
server_id = \"$server\"
user_id = \"$user\"
username = \"dev\"
server_name = \"tabbyfin dev\""
sign_ins="device_id = \"tabbyfin-shots-phone\"

[server]
$account

[[accounts]]
$account"
printf '%s' "$token" | put "tokens/${server}_$user"
printf '%s\n' "$sign_ins" | put accounts.toml

# A tidy status bar: half past eight, full battery and signal, no notifications.
adb shell settings put global sysui_demo_allowed 1
for command in "enter" "clock -e hhmm 2030" "battery -e level 100 -e plugged false" \
  "network -e wifi show -e level 4 -e fully true" "notifications -e visible false"; do
  adb shell am broadcast -a com.android.systemui.demo -e command $command > /dev/null
done

# Starts the app on Home and gives it time to load.
open() {
  adb shell am force-stop "$app"
  adb shell am start -n "$app/io.github.lgpy.tabbyfin.MainActivity" > /dev/null
  sleep "$1"
}
# Taps the first thing on the screen whose text or description starts with this.
tap() {
  local at
  adb shell uiautomator dump /sdcard/tabbyfin-ui.xml > /dev/null
  at=$(adb exec-out cat /sdcard/tabbyfin-ui.xml | python -I -c '
import sys
import xml.etree.ElementTree as ET
from re import findall
for node in ET.fromstring(sys.stdin.buffer.read().decode()).iter("node"):
    if any(node.get(k, "").startswith(sys.argv[1]) for k in ("text", "content-desc")):
        left, top, right, bottom = map(int, findall(r"\d+", node.get("bounds")))
        sys.stdout.write(f"{(left + right) // 2} {(top + bottom) // 2}")
        break
else:
    sys.exit(f"nothing on the screen says {sys.argv[1]!r}")
' "$1")
  # shellcheck disable=SC2086
  adb shell input tap $at
  sleep "$2"
}
shoot() {
  mkdir -p "$out"
  adb exec-out screencap -p | magick png:- -quality 92 "$out/$1.jpg"
  # The emulator's renderer sometimes gives out, and the app is black from then on.
  if magick "$out/$1.jpg" -format '%[fx:mean<0.02]' info: | grep -q 1; then
    echo "$out/$1.jpg came out black: restart the emulator and run this again" >&2
    exit 1
  fi
  echo "$out/$1.jpg"
}

for theme in dark light; do
  out=docs/screenshots/phone
  night=yes
  if [ "$theme" = light ]; then out=$out/light night=no; fi
  adb shell cmd uimode night "$night" > /dev/null
  printf 'theme = "%s"\nanimations = false\ncheck_for_updates = false\nlanguage = "en"\n%s\n' "$theme" "$sign_ins" | put config.toml
  # Once to fetch the pictures. Home's hero takes turns, so the shot is taken while the first
  # film is still up, too soon for an empty cache.
  open 14
  open 11
  shoot home
  tap Movies 7
  shoot library
  tap "$feature" 8
  shoot item
  open 11
  tap Account 3
  tap Settings 5
  shoot settings
done
adb shell am force-stop "$app"
bash dev/site-assets.sh