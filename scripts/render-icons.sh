#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.."
SVG=docs/brand/jadeslip-icon.svg
OUT=app/icons
for spec in 32x32.png:32 128x128.png:128 128x128@2x.png:256 icon.png:512; do
    rsvg-convert -w "${spec#*:}" -h "${spec#*:}" "$SVG" -o "$OUT/${spec%%:*}"
done
if command -v iconutil >/dev/null; then
    set=$(mktemp -d)/icon.iconset
    mkdir "$set"
    for size in 16 32 128 256 512; do
        rsvg-convert -w $size -h $size "$SVG" -o "$set/icon_${size}x${size}.png"
        rsvg-convert -w $((size * 2)) -h $((size * 2)) "$SVG" -o "$set/icon_${size}x${size}@2x.png"
    done
    iconutil -c icns "$set" -o "$OUT/icon.icns"
    rm -r "$(dirname "$set")"
fi
