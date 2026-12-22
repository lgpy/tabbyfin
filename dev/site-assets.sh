#!/usr/bin/env bash
# Regenerate the website's images (site/assets/) from their sources: the README's screenshots
# as WebP at two widths, and the icons from the app's. Run it after replacing a screenshot in
# docs/screenshots/ or changing the icon.
#
#   bash dev/site-assets.sh
#
# Needs ImageMagick (`magick`) on PATH. The social card (site/assets/og.jpg) isn't made here:
# dev/site-shots.sh takes it, after retaking the screenshots and running this.
set -euo pipefail

cd "$(dirname -- "$0")/.."
out=site/assets
mkdir -p "$out/screenshots"

for shot in docs/screenshots/*.jpg; do
  name=$(basename "$shot" .jpg)
  magick "$shot" -quality 90 -define webp:method=6 "$out/screenshots/$name.webp"
  magick "$shot" -resize 640x -quality 86 -define webp:method=6 "$out/screenshots/$name-640.webp"
done

# The light theme's copies. The player stays dark in both themes, so it has none.
for shot in docs/screenshots/light/*.jpg; do
  name=$(basename "$shot" .jpg)
  magick "$shot" -quality 90 -define webp:method=6 "$out/screenshots/$name-light.webp"
  magick "$shot" -resize 640x -quality 86 -define webp:method=6 "$out/screenshots/$name-light-640.webp"
done

# The phone in the hero, drawn under 200 px wide: one size, enough for a 3x display.
for shot in docs/screenshots/phone/*.jpg; do
  magick "$shot" -resize 540x -quality 86 -define webp:method=6 "$out/screenshots/phone-$(basename "$shot" .jpg).webp"
done
for shot in docs/screenshots/phone/light/*.jpg; do
  magick "$shot" -resize 540x -quality 86 -define webp:method=6 "$out/screenshots/phone-$(basename "$shot" .jpg)-light.webp"
done

# The features' small pictures, cut from the Home and Library screenshots: check them if either
# page's layout changes. Sintel stops short of its card's progress bar.
cut() { magick "docs/screenshots/$2.jpg" -crop "$3" +repage -quality 88 -define webp:method=6 "$out/screenshots/$1.webp"; }
cut still-sintel home 220x123+84+422
cut still-tears home 268x150+340+418
cut poster-spring library 199x301+1450+312
cut poster-cosmos-laundromat library 199x301+752+312
cut poster-sprite-fright library 199x301+54+703

cp packaging/tabbyfin.svg "$out/icon.svg"
magick packaging/tabbyfin.png -resize 32x32 "$out/icon-32.png"
# iOS draws the touch icon on black where it's transparent, so it gets the backdrop's colour.
magick packaging/tabbyfin.png -resize 148x148 -background '#1d1633' -gravity center -extent 180x180 "$out/apple-touch-icon.png"
