#!/usr/bin/env bash
# Package the pinned libraries privately, not as distro-wide replacements.
set -euo pipefail
dest="$1"
binary="$2"
rpath="$3"
mkdir -p "$dest"
for lib in libavcodec libavformat libavutil libswscale libswresample libx264; do
  cp -a "$RUSTYSNIP_MEDIA_PREFIX/lib/$lib".so* "$dest/"
done
for lib in "$dest"/*.so.*; do
  if [ -L "$lib" ]; then continue; fi
  patchelf --set-rpath '$ORIGIN' "$lib"
done
patchelf --set-rpath "$rpath" "$binary"
