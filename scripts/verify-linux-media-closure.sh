#!/usr/bin/env bash
# Verify actual ELF-loader resolution rather than matching a printed
# lexical path (e.g. /usr/bin/../lib/rustysnip). Never accept host media libs.
set -euo pipefail
binary="$1"
expected="$(realpath -e "$2")"
links="$(ldd "$binary")"
printf '%s\n' "$links"
if grep -Eiq 'libzvbi|libx265|not found' <<< "$links"; then
  echo 'Missing or prohibited dependency in packaged ELF closure' >&2
  exit 1
fi
for component in libavcodec libavformat libavutil libswscale libx264 libswresample; do
  path="$(awk -v component="$component" '$1 ~ ("^" component "\\.so\\.[0-9]+$") && $2 == "=>" {print $3}' <<< "$links")"
  # swresample is bundled, but a linker may omit the unused DT_NEEDED entry.
  if [ "$component" = libswresample ] && [ -z "$path" ]; then
    comp="$(find "$expected" -maxdepth 1 -name 'libswresample.so.*' -print -quit)"
    test -n "$comp" && test -e "$comp"
    continue
  fi
  if [ -z "$path" ] || [ ! -e "$path" ]; then
    echo "Missing required media component: $component ($path)" >&2
    exit 1
  fi
  actual="$(realpath -e "$path")"
  if [ "$(dirname "$actual")" != "$expected" ]; then
    echo "Incorrect media library origin: $component=$actual, expected $expected" >&2
    exit 1
  fi
done
