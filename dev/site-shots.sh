#!/usr/bin/env bash
# Retake the screenshots the website shows (docs/screenshots/, dark and light),
# from the real app, then the website's copies of them and its social card. Run it after the
# look of a page changes.
#
#   bash dev/site-shots.sh                    # all nine
#   bash dev/site-shots.sh dark-home light-item   # only these (dark|light-home|library|item|settings, dark-player)
#
# The app opens nine times at the top-left of the main display, 1728 x 1080, for about twenty
# seconds each: it needn't be in front, and nothing is typed or clicked. Look at the pictures
# afterwards: the pages are given a fixed time to load.
#
# The films are Blender Studio's open movies on a Jellyfin of their own (port 8098, kept in
# dev/.data/shots, stopped again at the end), with posters and metadata from TMDb. Big Buck
# Bunny is the real film, since its frames show; the others are black video of the right length.
# Beside them sits an open-licensed show, so the library has TV Shows and Home looks like a
# library with both: Latest split in two, the TV Shows tab in the bar.
# The first run downloads it (276 MB) and asks TMDb, so it needs the internet.
#
# Windows only (the capture is dev/shot-window.ps1). Needs Docker, ffmpeg and ImageMagick
# (`magick`) on PATH, and for the social card a Chromium browser: Edge or Chrome where they
# install, Playwright's headless shell, or the one named by TABBYFIN_BROWSER.
set -euo pipefail

case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) ;;
  *) echo "dev/site-shots.sh captures the window through Windows' API, so it only runs there" >&2; exit 1 ;;
esac

cd "$(dirname -- "$0")/.."
data=dev/.data/shots
movies=$data/media/Movies
# Created as the user first; Docker would create missing bind mounts as root.
mkdir -p "$data/config" "$data/cache" "$data/dl" "$movies"

feature="Big Buck Bunny (2008)"
if [ ! -s "$movies/$feature/$feature.mkv" ]; then
  if [ ! -s "$data/dl/bbb.mp4" ]; then
    curl -fL -sS -o "$data/dl/bbb.zip" https://download.blender.org/demo/movies/BBB/bbb_sunflower_1080p_30fps_normal.mp4.zip
    python -I -c "
import shutil, sys, zipfile
archive = zipfile.ZipFile(sys.argv[1])
film = next(entry for entry in archive.infolist() if entry.filename.lower().endswith('.mp4'))
with archive.open(film) as source, open(sys.argv[2], 'wb') as target:
    shutil.copyfileobj(source, target)
" "$data/dl/bbb.zip" "$data/dl/bbb.mp4"
    rm -f "$data/dl/bbb.zip"
  fi
  # Six chapters that each start on a well-lit frame: the server takes a chapter's image from
  # its start, and the item page shows them (`CHAPTERS` in site-shots.py).
  {
    printf ';FFMETADATA1\ntitle=Big Buck Bunny\n'
    starts=(25 245 275 335 365 455 596)
    for i in 0 1 2 3 4 5; do
      printf '\n[CHAPTER]\nTIMEBASE=1/1\nSTART=%d\nEND=%d\ntitle=Chapter %02d\n' "${starts[i]}" "${starts[i + 1]}" $((i + 1))
    done
  } > "$data/dl/chapters.txt"
  mkdir -p "$movies/$feature"
  ffmpeg -v error -y -i "$data/dl/bbb.mp4" -i "$data/dl/chapters.txt" -map 0:v:0 -map 0:a:0 \
    -map_metadata 1 -map_chapters 1 -c copy "$movies/$feature/$feature.mkv"
fi

# The other eight (`FILMS` in site-shots.py is all nine), named so TMDb finds them, with their length in seconds.
while IFS='|' read -r name seconds; do
  [ -s "$movies/$name/$name.mkv" ] && continue
  mkdir -p "$movies/$name"
  ffmpeg -v error -y -f lavfi -i color=c=black:s=320x180:r=1 -t "$seconds" -c:v libx264 -preset ultrafast "$movies/$name/$name.mkv"
done <<'FILMS'
Agent 327 Operation Barbershop (2017)|231
Charge (2022)|235
Cosmos Laundromat (2015)|730
Elephants Dream (2006)|654
Sintel (2010)|888
Spring (2019)|464
Sprite Fright (2021)|629
Tears of Steel (2012)|734
FILMS

# A show, so the library has TV Shows too: Home's Latest rows split in two, the bar gains its
# TV Shows tab, and Continue Watching can list an episode. It's the open-licensed web series
# Pioneer One, and TMDb gives its poster and stills.
shows=$data/media/Shows
show="Pioneer One (2010)"
for episode in 01 02 03; do
  dir="$shows/$show/Season 01"
  file="$dir/Pioneer One S01E$episode.mkv"
  [ -s "$file" ] && continue
  mkdir -p "$dir"
  ffmpeg -v error -y -f lavfi -i color=c=black:s=320x180:r=1 -t 1500 -c:v libx264 -preset ultrafast "$file"
done

compose=(docker compose -f dev/compose.yaml --profile shots)
"${compose[@]}" up -d jellyfin-shots
trap '"${compose[@]}" stop jellyfin-shots' EXIT
python -I dev/site-shots.py setup

bash dev/win-assets.sh
# The egui app: it takes a page and keys from the environment (TABBYFIN_ROUTE, TABBYFIN_KEYS).
cargo build -p tabbyfin
python -I dev/site-shots.py capture "$@"

# The full-size pictures, then the website's copies of them.
mkdir -p docs/screenshots/light
for picture in "$data"/png/*.png; do
  shot=$(basename "$picture" .png)
  case $shot in
    dark-*) magick "$picture" -quality 92 "docs/screenshots/${shot#dark-}.jpg" ;;
    light-*) magick "$picture" -quality 92 "docs/screenshots/light/${shot#light-}.jpg" ;;
  esac
done
bash dev/site-assets.sh

# The social card: dev/site-og.html, which shows the Home screenshot, as a 1200 x 630 picture.
browser=${TABBYFIN_BROWSER:-}
if [ -z "$browser" ]; then
  local_data=$(cygpath -u "${LOCALAPPDATA:-}")
  for candidate in \
    "$local_data"/ms-playwright/chromium_headless_shell-*/chrome-headless-shell-win64/chrome-headless-shell.exe \
    "/c/Program Files (x86)/Microsoft/Edge/Application/msedge.exe" \
    "/c/Program Files/Microsoft/Edge/Application/msedge.exe" \
    "/c/Program Files/Google/Chrome/Application/chrome.exe"; do
    if [ -x "$candidate" ]; then browser=$candidate; break; fi
  done
fi
if [ -z "$browser" ]; then
  echo "no Chromium browser found, so site/assets/og.jpg is as it was: set TABBYFIN_BROWSER to one and run this again" >&2
  exit 1
fi
card=$(mktemp -d)
"$browser" --headless --hide-scrollbars --force-device-scale-factor=1 --window-size=1200,630 \
  --user-data-dir="$(cygpath -w "$card/profile")" --screenshot="$(cygpath -w "$card/og.png")" \
  "file:///$(cygpath -m "$PWD")/dev/site-og.html" > /dev/null 2>&1
size=$(magick identify -format '%wx%h' "$card/og.png")
if [ "$size" != 1200x630 ]; then
  echo "the social card came out $size, not 1200x630: site/assets/og.jpg is as it was" >&2
  exit 1
fi
magick "$card/og.png" -quality 88 site/assets/og.jpg
# Chromium's debug log can still be held for a moment after it exits, which would fail the run.
rm -rf "$card" || true
echo "retaken: docs/screenshots, site/assets/screenshots and site/assets/og.jpg"
