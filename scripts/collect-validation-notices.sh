#!/usr/bin/env bash
# Collect reproducibility and license evidence from the exact runner.
# The resulting inventory is not a substitute for the pre-release license audit.
set -euo pipefail
DEST="$1"
BINARY="$2"
TESSDATA="${3:-}"
mkdir -p "$DEST"
cp LICENSE docs/THIRD_PARTY_NOTICES.md Cargo.lock "$DEST/"
INFO="$DEST/RUNTIME_BUILD_INFO.txt"
{
  printf 'Source SHA: %s\n' "$(git rev-parse HEAD)"
  uname -a
  rustc --version
  printf '\nLinked module versions (pkg-config)\n'
  for package in libavcodec libavformat libavutil libswscale libswresample tesseract lept; do
    printf '%s: ' "$package"
    pkg-config --modversion "$package"
  done
  # Inspect the actual linked library, not an unrelated ffmpeg CLI that
  # happens to be on the runner PATH. These are standard FFmpeg C APIs.
  printf '\nLinked libavcodec licensing and configure flags\n'
  libdir="$(pkg-config --variable=libdir libavcodec)"
  if [ "$(uname -s)" = Darwin ]; then library="$libdir/libavcodec.dylib"; else library="$libdir/libavcodec.so"; fi
  python3 - "$library" <<'PYTHON'
import ctypes
import sys
lib = ctypes.CDLL(sys.argv[1])
for name in ("avcodec_configuration", "avcodec_license"):
    function = getattr(lib, name)
    function.argtypes = []
    function.restype = ctypes.c_char_p
    print(name + ": " + function().decode("utf-8"))
PYTHON
  if command -v tesseract >/dev/null 2>&1; then
    printf '\nTesseract\n'
    tesseract --version
  fi
  printf '\nNative dependency inventory\n'
  if [ "$(uname -s)" = Linux ]; then
    links="$(ldd "$BINARY")"
    printf '%s\n' "$links"
    if printf '%s\n' "$links" | grep -F 'not found'; then
      echo 'Missing linked native dependency' >&2
      exit 1
    fi
    printf '\nDebian package inventory (binary, version, source, source version)\n'
    dpkg-query -W -f='${binary:Package}\t${Version}\t${source:Package}\t${source:Version}\n'
  else
    otool -L "$BINARY"
    if [ "${PACKAGE_ARCH:-}" = x64 ]; then
      /opt/local/bin/port -q installed
    else
      brew list --versions
    fi
    FRAMEWORKS="$(dirname "$BINARY")/../Frameworks"
    if [ -d "$FRAMEWORKS" ]; then
      while IFS= read -r -d '' library; do
        otool -L "$library"
      done < <(find "$FRAMEWORKS" -type f -print0)
    fi
  fi
  if [ -n "$TESSDATA" ]; then
    printf '\nBundled OCR model SHA-256\n'
    for model in "$TESSDATA"/*.traineddata; do
      test -f "$model" || continue
      if [ "$(uname -s)" = Darwin ]; then shasum -a 256 "$model"; else sha256sum "$model"; fi
    done
  fi
} >"$INFO" 2>&1
if grep -Fq -- '--enable-nonfree' "$INFO"; then
  echo 'FFmpeg build enables nonfree components. Do not redistribute.' >&2
  exit 1
fi

if [ "$(uname -s)" = Linux ]; then
  # Debian packages provide machine-readable copyright texts. Identify the
  # package owners for each linked shared object, resolving usrmerge aliases.
  mkdir -p "$DEST/debian-copyright"
  while IFS= read -r library; do
    path="$(readlink -f "$library")"
    owners="$(dpkg-query -S "$path" "$library" 2>/dev/null || true)"
    for owner in $(printf '%s\n' "$owners" | sed -n 's/: \/.*$//p' | tr ',' ' ' | sort -u); do
      copyright="/usr/share/doc/${owner%%:*}/copyright"
      if [ -f "$copyright" ]; then
        cp -L "$copyright" "$DEST/debian-copyright/$owner.txt"
      fi
    done
  done < <(ldd "$BINARY" | awk '$2 == "=>" && $3 ~ /^\// {print $3}')
  for package in tesseract-ocr-eng tesseract-ocr-spa; do
    copyright="/usr/share/doc/$package/copyright"
    if [ -f "$copyright" ]; then cp -L "$copyright" "$DEST/debian-copyright/$package.txt"; fi
  done
fi
