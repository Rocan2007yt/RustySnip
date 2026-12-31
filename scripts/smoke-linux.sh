#!/usr/bin/env bash
# Verify a real visible RustySnip window from the native binary, installed
# DEB or AppImage without accessing any personal desktop/clipboard.
set -euo pipefail
test "$#" -eq 1
binary="$(realpath "$1")"
test -x "$binary"
sandbox="$(mktemp -d)"
trap 'rm -rf "$sandbox"' EXIT
export XDG_CONFIG_HOME="$sandbox/config"
export XDG_CACHE_HOME="$sandbox/cache"
export XDG_DATA_HOME="$sandbox/data"
export XDG_RUNTIME_DIR="$sandbox/runtime"
mkdir -p "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$XDG_DATA_HOME" "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
export XDG_SESSION_TYPE=x11
export GDK_BACKEND=x11
export LIBGL_ALWAYS_SOFTWARE=1
unset WAYLAND_DISPLAY
# A dedicated session bus enables GTK/AppIndicator initialization; Xvfb uses
# only the generated display and does not access the user's desktop.
dbus-run-session -- xvfb-run -a -s '-screen 0 1024x768x24 -nolisten tcp -noreset' \
    bash -euo pipefail -c '
      setsid "$1" >"$2/startup.log" 2>&1 &
      app_pid=$!
      cleanup() {
        kill -TERM -- "-$app_pid" 2>/dev/null || true
        wait "$app_pid" 2>/dev/null || true
      }
      trap cleanup EXIT
      window=""
      for attempt in $(seq 1 60); do
        if ! kill -0 "$app_pid" 2>/dev/null; then
          wait "$app_pid" || status=$?
          cat "$2/startup.log"
          echo "RustySnip exited before opening a window: ${status:-0}" >&2
          exit 1
        fi
        window=$(xdotool search --onlyvisible --name "^RustySnip$" 2>/dev/null | head -n1 || true)
        if [ -n "$window" ]; then break; fi
        sleep 0.5
      done
      if [ -z "$window" ]; then
        cat "$2/startup.log"
        echo "RustySnip did not open a visible settings window" >&2
        exit 1
      fi
      geometry=$(xdotool getwindowgeometry --shell "$window")
      printf "%s\n" "$geometry"
      width=$(printf "%s\n" "$geometry" | sed -n "s/^WIDTH=//p")
      height=$(printf "%s\n" "$geometry" | sed -n "s/^HEIGHT=//p")
      test "$width" -ge 340
      test "$height" -ge 300
      sleep 2
      kill -0 "$app_pid"
      test -d "$XDG_CONFIG_HOME/RustySnip/logs"
      if grep -F "panicked at" "$2/startup.log" ||
        grep -R -F "la aplicación terminó con error" "$XDG_CONFIG_HOME/RustySnip/logs"; then
        cat "$2/startup.log"
        exit 1
      fi
      echo "Verified visible native RustySnip settings window ($width x $height)"
    ' _ "$binary" "$sandbox"
