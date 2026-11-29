#!/usr/bin/env bash
# Renders the Taco Stand SVG sources to the PNGs the addon ships: art/*.svg to textures/, art/icons/*.svg to icons/,
# art/icons/addon.svg to icon.png. Needs ImageMagick 7 (magick).
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$here/textures" "$here/icons"
for svg in "$here"/art/*.svg; do
  magick -background none "$svg" -resize 256x256 -strip -define png:exclude-chunk=date,time "PNG32:$here/textures/$(basename "${svg%.svg}").png"
done
for svg in "$here"/art/icons/*.svg; do
  name=$(basename "${svg%.svg}")
  if [ "$name" = addon ]; then
    magick -background none "$svg" -resize 512x512 -strip -define png:exclude-chunk=date,time "PNG32:$here/icon.png"
  else
    magick -background none "$svg" -resize 256x256 -strip -define png:exclude-chunk=date,time "PNG32:$here/icons/$name.png"
  fi
done
echo "rendered to $here/textures, $here/icons and $here/icon.png"
