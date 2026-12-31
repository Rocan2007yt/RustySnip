#!/bin/bash
# Validation-only native bundle, with runtime dependencies embedded.
set -euo pipefail

VERSION=$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')
APP="dist/RustySnip.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cp target/release/rustysnip "$APP/Contents/MacOS/rustysnip"
chmod +x "$APP/Contents/MacOS/rustysnip"
test "$(lipo -archs "$APP/Contents/MacOS/rustysnip")" = "$EXPECTED_ARCH"
BUILD_INFO="$(vtool -show-build "$APP/Contents/MacOS/rustysnip")"
printf '%s\n' "$BUILD_INFO"
MIN_OS=$(printf '%s\n' "$BUILD_INFO" | awk '$1 == "minos" || $1 == "version" {if (!found) {print $2; found=1}}')
if ! [[ "$MIN_OS" =~ ^[0-9]+\.[0-9]+(\.[0-9]+)?$ ]]; then
  echo "Unable to determine minimum macOS version: $MIN_OS" >&2
  exit 1
fi

# Icono .icns desde los PNG del pack (iconutil solo existe en macOS).
ICONSET="$(mktemp -d)/rusty-snip.iconset"
mkdir -p "$ICONSET"
cp assets/iconos/rusty-snip-icon-16.png   "$ICONSET/icon_16x16.png"
cp assets/iconos/rusty-snip-icon-32.png   "$ICONSET/icon_16x16@2x.png"
cp assets/iconos/rusty-snip-icon-32.png   "$ICONSET/icon_32x32.png"
cp assets/iconos/rusty-snip-icon-64.png   "$ICONSET/icon_32x32@2x.png"
cp assets/iconos/rusty-snip-icon-128.png  "$ICONSET/icon_128x128.png"
cp assets/iconos/rusty-snip-icon-256.png  "$ICONSET/icon_128x128@2x.png"
cp assets/iconos/rusty-snip-icon-256.png  "$ICONSET/icon_256x256.png"
cp assets/iconos/rusty-snip-icon-512.png  "$ICONSET/icon_256x256@2x.png"
cp assets/iconos/rusty-snip-icon-512.png  "$ICONSET/icon_512x512.png"
cp assets/iconos/rusty-snip-icon-1024.png "$ICONSET/icon_512x512@2x.png"
iconutil -c icns -o "$APP/Contents/Resources/rustysnip.icns" "$ICONSET"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>RustySnip</string>
    <key>CFBundleDisplayName</key>
    <string>RustySnip</string>
    <key>CFBundleIdentifier</key>
    <string>com.rustysnip.app</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleExecutable</key>
    <string>rustysnip</string>
    <key>CFBundleIconFile</key>
    <string>rustysnip.icns</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>LSMinimumSystemVersion</key>
    <string>${MIN_OS}</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>LSUIElement</key>
    <true/>
    <key>NSMicrophoneUsageDescription</key>
    <string>RustySnip necesita acceso al micrófono para grabar audio.</string>
    <key>NSScreenCaptureDescription</key>
    <string>RustySnip necesita el permiso de grabación de pantalla para capturar y grabar tu pantalla.</string>
</dict>
</plist>
PLIST

# Bundle dynamic libraries and OCR data for clean machines.
mkdir -p "$APP/Contents/share/tessdata"
if [ -n "${VALIDATION_TESSDATA:-}" ]; then
  TESSDATA="$VALIDATION_TESSDATA"
  test -f "$TESSDATA/spa.traineddata"
else
  TESSDATA="$(brew --prefix tesseract)/share/tessdata"
  if [ ! -f "$TESSDATA/eng.traineddata" ]; then TESSDATA="$(brew --prefix)/share/tessdata"; fi
fi
test -f "$TESSDATA/eng.traineddata"
cp "$TESSDATA/eng.traineddata" "$APP/Contents/share/tessdata/"
if [ -f "$TESSDATA/osd.traineddata" ]; then cp "$TESSDATA/osd.traineddata" "$APP/Contents/share/tessdata/"; fi
if [ -f "$TESSDATA/spa.traineddata" ]; then
  cp "$TESSDATA/spa.traineddata" "$APP/Contents/share/tessdata/"
else
  # Homebrew's tesseract only includes eng/osd; fetch the one missing
  # supported language (rather than bundling hundreds of unused models).
  curl --fail --location --retry 3 -o "$APP/Contents/share/tessdata/spa.traineddata" \
    https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/4.1.0/spa.traineddata
  printf '%s  %s\n' 6f2e04d02774a18f01bed44b1111f2cd7f3ba7ac9dc4373cd3f898a40ea6b464 "$APP/Contents/share/tessdata/spa.traineddata" | shasum -a 256 -c -
  curl --fail --location --retry 3 -o "$APP/Contents/Resources/TESSDATA_FAST_LICENSE.txt" \
    https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/4.1.0/LICENSE
  printf '%s  %s\n' cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30 "$APP/Contents/Resources/TESSDATA_FAST_LICENSE.txt" | shasum -a 256 -c -
fi
test -s "$APP/Contents/share/tessdata/spa.traineddata"
# MacPorts binaries can have tight Mach-O header padding. @rpath/ is shorter
# than /opt/local/lib/, unlike @executable_path/../Frameworks/ (which did not fit).
BUNDLE_PREFIX='@executable_path/../Frameworks/'
if [ "$PACKAGE_ARCH" = "x64" ]; then BUNDLE_PREFIX='@rpath/'; fi
DYLIB_LOG="$(mktemp)"
dylibbundler -od -b -x "$APP/Contents/MacOS/rustysnip" -d "$APP/Contents/Frameworks/" -p "$BUNDLE_PREFIX" 2>&1 | tee "$DYLIB_LOG"
if [ "$PACKAGE_ARCH" = "x64" ]; then
  # The app's LC_RPATH makes @rpath references resolve from the relocated app.
  # Strip non-bundle build paths to ensure the bundled libraries are used.
  while IFS= read -r -d '' lib; do
    while IFS= read -r rpath; do
      case "$rpath" in
        /opt/local/*|/opt/homebrew/*|/usr/local/*|/private/*|/Users/*)
          install_name_tool -delete_rpath "$rpath" "$lib"
          ;;
      esac
    done < <(otool -l "$lib" | awk '$1 == "cmd" && $2 == "LC_RPATH" {r=1; next} r && $1 == "path" {print $2; r=0}')
  done < <(find "$APP/Contents/MacOS" "$APP/Contents/Frameworks" -type f -print0)
  RUNPATH='@executable_path/../Frameworks'
  if ! otool -l "$APP/Contents/MacOS/rustysnip" | awk '$1 == "cmd" && $2 == "LC_RPATH" {r=1; next} r && $1 == "path" {print $2; r=0}' | grep -Fx "$RUNPATH"; then
    install_name_tool -add_rpath "$RUNPATH" "$APP/Contents/MacOS/rustysnip"
  fi
  otool -l "$APP/Contents/MacOS/rustysnip" | awk '$1 == "cmd" && $2 == "LC_RPATH" {r=1; next} r && $1 == "path" {print $2; r=0}' | grep -Fx "$RUNPATH"
fi
while IFS= read -r -d '' lib; do
  DEPENDENCIES="$(otool -L "$lib" | tail -n +2)"
  if printf '%s\n' "$DEPENDENCIES" | grep -E '^[[:space:]]+(/opt/homebrew/|/opt/local/|/usr/local/|/private/|/Users/)'; then
    echo "Unbundled dependency: $lib" >&2
    exit 1
  fi
  if [ "$PACKAGE_ARCH" = "x64" ]; then
    while IFS= read -r dep; do
      case "$dep" in
        @rpath/*)
          test -f "$APP/Contents/Frameworks/${dep#@rpath/}" || { echo "Missing bundled dependency: $dep in $lib" >&2; exit 1; }
          ;;
      esac
    done < <(printf '%s\n' "$DEPENDENCIES" | awk '{print $1}')
  fi
done < <(find "$APP/Contents/MacOS" "$APP/Contents/Frameworks" -type f -print0)
# Require all six pinned media components in the relocated bundle.
if [ -n "${RUSTYSNIP_MEDIA_PREFIX:-}" ]; then
  for component in libavcodec libavformat libavutil libswscale libswresample libx264; do
    find "$APP/Contents/Frameworks" -name "$component.*.dylib" -print -quit | grep .
  done
  while IFS= read -r -d '' library; do
    if otool -L "$library" | grep -Ei 'libzvbi|libx265|libfdk'; then exit 1; fi
  done < <(find "$APP/Contents/Frameworks" -type f -print0)
fi
bash scripts/collect-validation-notices.sh "$APP/Contents/Resources/notices" "$APP/Contents/MacOS/rustysnip" "$APP/Contents/share/tessdata" "$DYLIB_LOG"
cmp docs/DISTRIBUTION_NOTICE.md "$APP/Contents/Resources/notices/DISTRIBUTION_NOTICE.md"
test -s "$APP/Contents/Resources/notices/media-provenance/FFMPEG-COPYING.GPLv3.txt"
rm -f "$DYLIB_LOG"
codesign --force --deep -s - "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"
plutil -lint "$APP/Contents/Info.plist"
DMG_STAGE="$(mktemp -d)"
trap 'rm -rf "$DMG_STAGE"' EXIT
cp -R "$APP" "$DMG_STAGE/"
ln -s /Applications "$DMG_STAGE/Applications"
DMG="dist/RustySnip-${VERSION}-macos-${PACKAGE_ARCH}.dmg"
for attempt in 1 2 3; do
  if hdiutil create -volname RustySnip -srcfolder "$DMG_STAGE" -ov -format UDZO "$DMG"; then break; fi
  rm -f "$DMG"
  if [ "$attempt" -eq 3 ]; then exit 1; fi
  sleep 10
done
hdiutil verify "$DMG"
test -s "$DMG"
# Verify the delivered image itself, not just the source bundle directory.
MOUNT="$(mktemp -d)"
trap 'hdiutil detach "$MOUNT" >/dev/null 2>&1 || true; rmdir "$MOUNT" 2>/dev/null || true; rm -rf "$DMG_STAGE"' EXIT
hdiutil attach -nobrowse -readonly -mountpoint "$MOUNT" "$DMG"
MOUNT_APP="$MOUNT/RustySnip.app"
test -x "$MOUNT_APP/Contents/MacOS/rustysnip"
test "$(lipo -archs "$MOUNT_APP/Contents/MacOS/rustysnip")" = "$EXPECTED_ARCH"
test "$(plutil -extract CFBundleShortVersionString raw -o - "$MOUNT_APP/Contents/Info.plist")" = "$VERSION"
codesign --verify --deep --strict --verbose=2 "$MOUNT_APP"
cmp docs/DISTRIBUTION_NOTICE.md "$MOUNT_APP/Contents/Resources/notices/DISTRIBUTION_NOTICE.md"
test -s "$MOUNT_APP/Contents/Resources/notices/media-provenance/FFMPEG-COPYING.GPLv3.txt"
cmp "$APP/Contents/MacOS/rustysnip" "$MOUNT_APP/Contents/MacOS/rustysnip"
hdiutil detach "$MOUNT"
rmdir "$MOUNT"
trap 'rm -rf "$DMG_STAGE"' EXIT
shasum -a 256 "$DMG"
