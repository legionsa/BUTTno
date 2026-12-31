#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="BUTTno"
VERSION="$(grep '^version' "$ROOT/Cargo.toml" | head -1 | sed 's/.*"\(.*\)"/\1/')"
VERSION="${VERSION//-/}"
export BUTTNO_PUBLIC_BUILD="${BUTTNO_PUBLIC_BUILD:-1}"
export BUTTNO_DISPLAY_VERSION="$VERSION"
BUILD_DIR="$ROOT/target/release"
DIST_DIR="$ROOT/dist"
APP_DIR="$DIST_DIR/$APP_NAME.app"
DMG_PATH="$DIST_DIR/${APP_NAME}-${VERSION}.dmg"
STAGING="$(mktemp -d "${TMPDIR:-/tmp}/buttno-dmg.XXXXXX")"
trap 'rm -rf "$STAGING"' EXIT

cd "$ROOT"
cargo build --release

rm -rf "$APP_DIR" "$STAGING" "$DMG_PATH"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

cp "$BUILD_DIR/buttno" "$APP_DIR/Contents/MacOS/buttno"
chmod +x "$APP_DIR/Contents/MacOS/buttno"

if [ -f "$ROOT/assets/BUTTno.icns" ]; then
  cp "$ROOT/assets/BUTTno.icns" "$APP_DIR/Contents/Resources/BUTTno.icns"
fi

cat > "$APP_DIR/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>${APP_NAME}</string>
  <key>CFBundleDisplayName</key><string>${APP_NAME}</string>
  <key>CFBundleIdentifier</key><string>app.buttno.desktop</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>buttno</string>
  <key>CFBundleIconFile</key><string>BUTTno.icns</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>BUTTno needs microphone access to capture audio for streaming and recording.</string>
  <key>NSLocalNetworkUsageDescription</key><string>BUTTno uses the local network for streaming servers, listener statistics and remote control.</string>
  <key>NSAudioCaptureUsageDescription</key><string>BUTTno records system audio when an output device is selected as a loopback input.</string>
  <key>NSAppleEventsUsageDescription</key><string>BUTTno reads the current track from Music, Spotify or Vox when player metadata is enabled.</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.music</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
</dict>
</plist>
PLIST

if command -v codesign >/dev/null 2>&1; then
  if [ -n "${MACOS_SIGN_IDENTITY:-}" ]; then
    codesign --force --options runtime --timestamp --sign "$MACOS_SIGN_IDENTITY" "$APP_DIR/Contents/MacOS/buttno"
    codesign --force --options runtime --timestamp --sign "$MACOS_SIGN_IDENTITY" "$APP_DIR"
    codesign --verify --deep --strict --verbose=2 "$APP_DIR"
  else
    codesign --force --deep --sign - "$APP_DIR" >/dev/null 2>&1 || true
    codesign --verify --deep --strict "$APP_DIR" >/dev/null 2>&1 || true
  fi
fi

if [ -n "${MACOS_SIGN_IDENTITY:-}" ] && [ -n "${MACOS_NOTARY_PROFILE:-}" ]; then
  NOTARY_ZIP="$(mktemp -t buttno-notary).zip"
  rm -f "$NOTARY_ZIP"
  ditto -c -k --keepParent "$APP_DIR" "$NOTARY_ZIP"
  xcrun notarytool submit "$NOTARY_ZIP" --keychain-profile "$MACOS_NOTARY_PROFILE" --wait
  rm -f "$NOTARY_ZIP"
  xcrun stapler staple "$APP_DIR"
fi

mkdir -p "$STAGING"
cp -R "$APP_DIR" "$STAGING/"
ln -s /Applications "$STAGING/Applications"

TMP_DMG="$(mktemp -t buttno-dmg).dmg"
rm -f "$TMP_DMG"
diskutil image create from "$STAGING" --volumeName "${APP_NAME} ${VERSION}" --format UDZO "$TMP_DMG" >/dev/null
mv "$TMP_DMG" "$DMG_PATH"

echo "$DMG_PATH"
