#!/usr/bin/env bash
# Build the *same* audited media source on every Unix target. No system
# full-FFmpeg or unrelated GPL-2-only codec libraries (e.g. libzvbi).
set -euo pipefail
PREFIX="$1"
EVIDENCE="$2"
WORK="$3"
mkdir -p "$PREFIX" "$EVIDENCE" "$WORK"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
X264_COMMIT=b35605ace3ddf7c1a5d67a2eb553f034aef41d55
X264_ARCHIVE="x264-$X264_COMMIT.tar.bz2"
X264_SHA=6eeb82934e69fd51e043bd8c5b0d152839638d1ce7aa4eea65a3fedcf83ff224
FFMPEG_VERSION=9.1
FFMPEG_ARCHIVE="ffmpeg-$FFMPEG_VERSION.tar.xz"
FFMPEG_SHA=1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
JOBS="${CARGO_BUILD_JOBS:-2}"
download() {
  local url="$1" file="$2" digest="$3"
  curl --fail --location --retry 3 -o "$file" "$url"
  if [ "$(uname -s)" = Darwin ]; then
    printf '%s  %s\n' "$digest" "$file" | shasum -a 256 -c -
  else
    printf '%s  %s\n' "$digest" "$file" | sha256sum -c -
  fi
}
# MacPorts' verified immutable distfile for the official VideoLAN commit
# (the same revision used by previous MacPorts/Homebrew x264 packages).
download "https://distfiles.macports.org/x264/$X264_ARCHIVE" "$EVIDENCE/$X264_ARCHIVE" "$X264_SHA"
download "https://ffmpeg.org/releases/$FFMPEG_ARCHIVE" "$EVIDENCE/$FFMPEG_ARCHIVE" "$FFMPEG_SHA"
printf '%s  %s\n%s  %s\n' "$X264_SHA" "$X264_ARCHIVE" "$FFMPEG_SHA" "$FFMPEG_ARCHIVE" > "$EVIDENCE/SHA256SUMS.txt"
printf '%s\n' "x264 upstream: https://code.videolan.org/videolan/x264/-/commit/$X264_COMMIT" \
  "x264 archive: https://distfiles.macports.org/x264/$X264_ARCHIVE" \
  "FFmpeg archive: https://ffmpeg.org/releases/$FFMPEG_ARCHIVE" > "$EVIDENCE/SOURCES.txt"
tar -xf "$EVIDENCE/$X264_ARCHIVE" -C "$WORK"
tar -xf "$EVIDENCE/$FFMPEG_ARCHIVE" -C "$WORK"
X264_SOURCE="$(find "$WORK" -maxdepth 1 -type d -name "x264-*$X264_COMMIT*" -print -quit)"
FFMPEG_SOURCE="$WORK/ffmpeg-$FFMPEG_VERSION"
test -f "$X264_SOURCE/configure"
test -f "$FFMPEG_SOURCE/configure"
cp "$X264_SOURCE/COPYING" "$EVIDENCE/X264-COPYING.txt"
cp "$FFMPEG_SOURCE/COPYING.GPLv3" "$EVIDENCE/FFMPEG-COPYING.GPLv3.txt"
cp "$FFMPEG_SOURCE/COPYING.GPLv2" "$EVIDENCE/FFMPEG-COPYING.GPLv2.txt"
cp "$FFMPEG_SOURCE/LICENSE.md" "$EVIDENCE/FFMPEG-LICENSE.md"

X264_ARGS=(
  "--prefix=$PREFIX" --enable-shared --enable-pic --disable-cli
  --disable-avs --disable-swscale --disable-lavf --disable-ffms
  --disable-gpac --disable-lsmash --disable-opencl
)
FFMPEG_ARGS=(
  "--prefix=$PREFIX" --enable-shared --disable-static --enable-pic
  --disable-autodetect --enable-gpl --enable-version3 --enable-libx264
  --disable-everything --disable-network --disable-programs --disable-doc
  --disable-debug --disable-avdevice --disable-avfilter
  --enable-avcodec --enable-avformat --enable-avutil
  --enable-swscale --enable-swresample
  --enable-encoder=libx264,aac
  --enable-decoder=h264,aac
  --enable-muxer=mp4 --enable-demuxer=mov
  --enable-parser=h264,aac
  --enable-bsf=h264_mp4toannexb,aac_adtstoasc
  --enable-protocol=file
)
if [ "$(uname -s)" = Darwin ]; then
  # The app relocates bundled dylibs; reserve Mach-O load-command space.
  X264_ARGS+=("--extra-ldflags=-Wl,-headerpad_max_install_names")
  FFMPEG_ARGS+=("--extra-ldflags=-Wl,-headerpad_max_install_names")
fi
{
  printf 'x264 configure'; printf ' %q' "${X264_ARGS[@]}"; printf '\n'
  printf 'FFmpeg configure'; printf ' %q' "${FFMPEG_ARGS[@]}"; printf '\n'
  uname -a
  cc --version
  if command -v nasm >/dev/null 2>&1; then nasm -v; fi
} > "$EVIDENCE/BUILD_CONFIGURATION.txt"

(
  cd "$X264_SOURCE"
  ./configure "${X264_ARGS[@]}"
  make -j"$JOBS"
  make install
)
export PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig:${PKG_CONFIG_PATH:-}"
export LD_LIBRARY_PATH="$PREFIX/lib:${LD_LIBRARY_PATH:-}"
if [ "$(uname -s)" = Darwin ]; then
  export DYLD_LIBRARY_PATH="$PREFIX/lib:${DYLD_LIBRARY_PATH:-}"
fi
(
  cd "$FFMPEG_SOURCE"
  ./configure "${FFMPEG_ARGS[@]}"
  make -j"$JOBS"
  make install
)
python3 "$ROOT/scripts/verify-media-libs.py" "$PREFIX/lib" | tee "$EVIDENCE/EFFECTIVE_MEDIA_LICENSE.txt"
# Inspect the actual linked closure; the complete FFmpeg build must contain
# no unrelated external codecs or incompatible teletext components.
if [ "$(uname -s)" = Darwin ]; then
  otool -L "$PREFIX/lib"/libavcodec.dylib "$PREFIX/lib"/libavformat.dylib "$PREFIX/lib"/libx264.dylib > "$EVIDENCE/MEDIA_LINKS.txt"
else
  ldd "$PREFIX/lib/libavcodec.so" "$PREFIX/lib/libavformat.so" "$PREFIX/lib/libx264.so" > "$EVIDENCE/MEDIA_LINKS.txt"
fi
cat "$EVIDENCE/MEDIA_LINKS.txt"
if grep -Eiq 'libzvbi|libx265|libfdk|not found' "$EVIDENCE/MEDIA_LINKS.txt"; then
  echo 'Unexpected or missing dependency in minimal media build' >&2
  exit 1
fi
cc -std=c11 -Wall -Wextra -Werror "$ROOT/tests/fixtures/media-codec-smoke.c" \
    $(pkg-config --cflags --libs libavcodec libavformat libavutil) -o "$WORK/media-codec-smoke"
"$WORK/media-codec-smoke" "$WORK/synthetic-media.mp4"
test -s "$WORK/synthetic-media.mp4"
cp "$ROOT/scripts/build-minimal-media.sh" "$ROOT/scripts/verify-media-libs.py" "$ROOT/tests/fixtures/media-codec-smoke.c" "$EVIDENCE/"
