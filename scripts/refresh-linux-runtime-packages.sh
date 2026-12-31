#!/usr/bin/env bash
# Only update the installed native runtime closure seen in the last
# successful AppImage. Never run a broad distribution/OS upgrade.
set -euo pipefail
REPORT="$1"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PACKAGES=()
mapfile -t all < <(grep -E '^[a-z0-9][a-z0-9+.-]*(:[a-z0-9-]+)?$' "$ROOT/installer/linux-bundled-runtime-packages.txt")
if [ "${#all[@]}" -ne 93 ]; then
  echo 'Unexpected previous-runtime-package inventory' >&2
  exit 1
fi
printf 'package\tbefore\tafter\tapt_candidate\n' > "$REPORT"
declare -A before
for package in "${all[@]}"; do
  status="$(dpkg-query -W -f='${db:Status-Status}\t${Version}' "$package" 2>/dev/null || true)"
  if [[ "$status" == installed$'\t'* ]]; then
    PACKAGES+=("$package")
    before["$package"]="${status#*$'\t'}"
  else
    printf '%s\tNOT_INSTALLED\tNOT_INSTALLED\tNOT_APPLICABLE\n' "$package" >> "$REPORT"
  fi
done
test "${#PACKAGES[@]}" -gt 0
# APT still uses normal authenticated Ubuntu archive verification. Do not
# allow package removals, paid repositories, unauthenticated downloads or a
# full apt upgrade. Installed libraries are the only explicit targets.
sudo apt-get -o APT::Get::Always-Include-Phased-Updates=true install -y --only-upgrade --no-remove --no-install-recommends "${PACKAGES[@]}"
for package in "${PACKAGES[@]}"; do
  installed="$(dpkg-query -W -f='${Version}' "$package")"
  candidate="$(apt-cache -o APT::Get::Always-Include-Phased-Updates=true policy "$package" | sed -n 's/^[[:space:]]*Candidate: //p')"
  printf '%s\t%s\t%s\t%s\n' "$package" "${before[$package]}" "$installed" "$candidate" >> "$REPORT"
  if [ -z "$candidate" ] || [ "$candidate" = "(none)" ] || [ "$installed" != "$candidate" ]; then
    echo "Runtime library not at authenticated APT candidate: $package ($installed vs $candidate)" >&2
    exit 1
  fi
done
# Explicit floors for concrete security/regression advisories confirmed
# after the prior successful package's runner image was built.
# USN-9466-1, USN-9627-1, USN-9722-1, USN-8495-2, USN-9887-1.
while read -r package minimum; do
  version="$(dpkg-query -W -f='${Version}' "$package")"
  if ! dpkg --compare-versions "$version" ge "$minimum"; then
    echo "Known security/regression update missing: $package $version (<$minimum)" >&2
    exit 1
  fi
done <<'FLOORS'
libssl3t64:amd64 3.0.13-0ubuntu3.18
libzstd1:amd64 1.5.5+dfsg2-2ubuntu0.1
libopenjp2-7:amd64 2.5.0-2ubuntu0.6
libnghttp2-14:amd64 1.59.0-1ubuntu0.5
libkrb5-3:amd64 1.20.1-6ubuntu2.13
FLOORS
cat "$REPORT"
