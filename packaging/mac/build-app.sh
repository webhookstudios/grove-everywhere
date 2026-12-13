#!/bin/bash
# Makes Grove.app and Grove-<version>-macos-universal.dmg from a universal (Apple silicon + Intel)
# grove program. The app is ad-hoc signed, not notarized.
#
#   packaging/mac/build-app.sh <universal-grove-program> <output-folder>
set -euo pipefail
cd "$(dirname "$0")/../.."

BIN=${1:?usage: build-app.sh <universal-grove-program> <output-folder>}
OUT=${2:?usage: build-app.sh <universal-grove-program> <output-folder>}
VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version = "\(.*\)"/\1/p;}' Cargo.toml)
[[ -n "$VERSION" ]] || { echo "could not read the version from Cargo.toml" >&2; exit 1; }

APP="$OUT/Grove.app"
DMG="$OUT/Grove-$VERSION-macos-universal.dmg"
rm -rf "$APP" "$DMG" "$OUT/dmg" "$OUT/Grove.iconset"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/grove"
chmod +x "$APP/Contents/MacOS/grove"
cp LICENSE "$APP/Contents/Resources/LICENSE.txt"

# Icon: one 1024 px picture in every size macOS asks for.
ICONSET="$OUT/Grove.iconset"; mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s packaging/mac/icon-1024.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) packaging/mac/icon-1024.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/Grove.icns"
rm -rf "$ICONSET"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Grove</string>
  <key>CFBundleDisplayName</key><string>Grove</string>
  <key>CFBundleIdentifier</key><string>io.github.webhookstudios.Grove</string>
  <key>CFBundleExecutable</key><string>grove</string>
  <key>CFBundleIconFile</key><string>Grove</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>Webhook Studios. GPL-2.0.</string>
</dict></plist>
PLIST

xattr -cr "$APP"
codesign --force --deep --sign - "$APP"
codesign --verify --deep --strict "$APP"
echo "Built $APP ($(lipo -archs "$APP/Contents/MacOS/grove"))"

# Disk image: Grove next to a shortcut to Applications.
STAGE="$OUT/dmg"; mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "Grove" -srcfolder "$STAGE" -format UDZO -ov "$DMG"
rm -rf "$STAGE"
(cd "$OUT" && shasum -a 256 "$(basename "$DMG")" > SHA256SUMS.txt)
echo "Built $DMG"
