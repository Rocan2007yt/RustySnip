#!/usr/bin/env bash
# Collect reproducibility and license evidence from the exact runner.
# The resulting inventory is not a substitute for the pre-release license audit.
set -euo pipefail
DEST="$1"
BINARY="$2"
TESSDATA="${3:-}"
DYLIB_LOG="${4:-}"
DLOPEN_LIBS=()
if [ "$(uname -s)" = Linux ] && [ -n "${RUSTYSNIP_DLOPEN_LIBS:-}" ]; then
  IFS=: read -r -a DLOPEN_LIBS <<< "$RUSTYSNIP_DLOPEN_LIBS"
  for library in "${DLOPEN_LIBS[@]}"; do test -e "$library"; done
fi
mkdir -p "$DEST"
if [ -n "${RUSTYSNIP_RUNTIME_SECURITY_REPORT:-}" ]; then
  cp "$RUSTYSNIP_RUNTIME_SECURITY_REPORT" "$DEST/RUNTIME_SECURITY_UPGRADE.tsv"
fi
cp LICENSE docs/DISTRIBUTION_NOTICE.md docs/THIRD_PARTY_NOTICES.md docs/RELEASE_SOURCE_COMPLIANCE.md Cargo.lock "$DEST/"
if [ -n "${RUSTYSNIP_MEDIA_SOURCE_DIR:-}" ]; then
  mkdir -p "$DEST/media-provenance"
  cp "$RUSTYSNIP_MEDIA_SOURCE_DIR"/*.txt "$RUSTYSNIP_MEDIA_SOURCE_DIR"/FFMPEG-LICENSE.md "$DEST/media-provenance/"
fi
python3 scripts/collect-rust-notices.py "$DEST/rust-notices"
INFO="$DEST/RUNTIME_BUILD_INFO.txt"
trap 'if [ -f "$INFO" ]; then tail -n 50 "$INFO" >&2; fi' ERR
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
    for target in "$BINARY" "${DLOPEN_LIBS[@]}"; do
      printf '\nLinked dependencies of %s\n' "$target"
      links="$(ldd "$target")"
      printf '%s\n' "$links"
      if printf '%s\n' "$links" | grep -F 'not found'; then
        echo 'Missing linked native dependency' >&2
        exit 1
      fi
    done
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
if grep -Eiq -- 'avcodec_license:.*(nonfree|unredistributable)|--enable-nonfree' "$INFO"; then
  echo 'FFmpeg build enables nonfree components. Do not redistribute.' >&2
  exit 1
fi

if [ "$(uname -s)" = Linux ]; then
  # Debian packages provide machine-readable copyright texts. Identify the
  # package owners for each linked shared object, resolving usrmerge aliases.
  mkdir -p "$DEST/debian-copyright"
  printf 'library\tbinary_package\tbinary_version\tsource_package\tsource_version\n' > "$DEST/native-owners.tsv"
  while IFS= read -r library; do
    path="$(readlink -f "$library")"
    if [ -n "${RUSTYSNIP_MEDIA_PREFIX:-}" ] && [[ "$path" = "$RUSTYSNIP_MEDIA_PREFIX"/lib/* ]]; then
      case "$(basename "$path")" in
        libav*|libsw*) printf '%s\tpinned-media:ffmpeg\t9.1\tffmpeg\t9.1\n' "$library" >> "$DEST/native-owners.tsv"; continue ;;
        libx264*) printf '%s\tpinned-media:x264\tb35605ace3ddf7c1a5d67a2eb553f034aef41d55\tx264\tb35605ace3ddf7c1a5d67a2eb553f034aef41d55\n' "$library" >> "$DEST/native-owners.tsv"; continue ;;
      esac
    fi
    owners="$(dpkg-query -S "$path" "$library" 2>/dev/null || true)"
    names="$(printf '%s\n' "$owners" | sed -n 's/: \/.*$//p' | tr ',' ' ' | sort -u)"
    if [ -z "$names" ]; then
      printf '%s\tUNRESOLVED\n' "$library" >> "$DEST/native-owners.tsv"
    fi
    for owner in $names; do
      if ! [[ "$owner" =~ ^[a-z0-9][a-z0-9+.-]*(:[a-z0-9-]+)?$ ]]; then
        printf '%s\tUNRESOLVED\n' "$library" >> "$DEST/native-owners.tsv"
        continue
      fi
      metadata="$(dpkg-query -W -f='${binary:Package}\t${Version}\t${source:Package}\t${source:Version}' "$owner" 2>/dev/null || true)"
      if [ -z "$metadata" ]; then
        printf '%s\tUNRESOLVED\n' "$library" >> "$DEST/native-owners.tsv"
        continue
      fi
      printf '%s\t%s\n' "$library" "$metadata" >> "$DEST/native-owners.tsv"
      copyright="/usr/share/doc/${owner%%:*}/copyright"
      if [ -f "$copyright" ]; then
        cp -L "$copyright" "$DEST/debian-copyright/$owner.txt"
      fi
    done
  done < <(
    for target in "$BINARY" "${DLOPEN_LIBS[@]}"; do
      if [ "$target" != "$BINARY" ]; then printf '%s\n' "$target"; fi
      ldd "$target" | awk '$2 == "=>" && $3 ~ /^\// {print $3}'
    done | sort -u
  )
  for package in tesseract-ocr-eng tesseract-ocr-spa; do
    printf 'OCR model\t' >> "$DEST/native-owners.tsv"
    dpkg-query -W -f='${binary:Package}\t${Version}\t${source:Package}\t${source:Version}\n' "$package" >> "$DEST/native-owners.tsv"
    copyright="/usr/share/doc/$package/copyright"
    if [ -f "$copyright" ]; then cp -L "$copyright" "$DEST/debian-copyright/$package.txt"; fi
  done
elif [ -n "$DYLIB_LOG" ]; then
  python3 scripts/collect-macos-provenance.py "$DYLIB_LOG" "$DEST/native-provenance"
fi
