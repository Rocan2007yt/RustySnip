#!/bin/bash
# Crea RustySnip.app (bundle macOS) desde target/release/rustysnip y lo
# comprime en dist/RustySnip-<version>-macos.zip. Firma ad-hoc (sin
# notarizar): la primera apertura requiere clic derecho → Abrir.
set -euo pipefail

VERSION=$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')
APP="dist/RustySnip.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cp target/release/rustysnip "$APP/Contents/MacOS/rustysnip"
chmod +x "$APP/Contents/MacOS/rustysnip"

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
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>LSUIElement</key>
    <true/>
    <key>NSScreenCaptureDescription</key>
    <string>RustySnip necesita el permiso de grabación de pantalla para capturar y grabar tu pantalla.</string>
</dict>
</plist>
PLIST

# Firma ad-hoc (sin certificado de desarrollador ni notarización).
codesign --force --deep -s - "$APP"

mkdir -p dist
ditto -c -k --keepParent "$APP" "dist/RustySnip-${VERSION}-macos.zip"
echo "Creado dist/RustySnip-${VERSION}-macos.zip"

# DMG instalador: .app + enlace a /Applications (arrastrar para instalar).
DMG_STAGE="$(mktemp -d)"
cp -R "$APP" "$DMG_STAGE/"
ln -s /Applications "$DMG_STAGE/Applications"
hdiutil create -volname "RustySnip" -srcfolder "$DMG_STAGE" -ov -format UDZO "dist/RustySnip-${VERSION}-macos.dmg"
echo "Creado dist/RustySnip-${VERSION}-macos.dmg"
