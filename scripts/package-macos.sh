#!/usr/bin/env bash
set -euo pipefail

VERSION=""
BUILD_NUMBER=""
ARCH=""
BIN_DIR=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) VERSION="$2"; shift 2 ;;
    --build) BUILD_NUMBER="$2"; shift 2 ;;
    --arch) ARCH="$2"; shift 2 ;;
    --bin-dir) BIN_DIR="$2"; shift 2 ;;
    *) echo "Unknown argument: $1" >&2; exit 1 ;;
  esac
done

if [[ -z "$VERSION" || -z "$BUILD_NUMBER" || -z "$ARCH" || -z "$BIN_DIR" ]]; then
  echo "Usage: $0 --version <X.Y.Z> --build <N> --arch <arm64|x64> --bin-dir <path>" >&2
  exit 1
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

MAIN_BIN="$BIN_DIR/mypasskey"
HOST_BIN="$BIN_DIR/mypasskey-native-host"
if [[ ! -f "$MAIN_BIN" ]]; then echo "Missing binary: $MAIN_BIN" >&2; exit 1; fi
if [[ ! -f "$HOST_BIN" ]]; then echo "Missing binary: $HOST_BIN" >&2; exit 1; fi

DIST_DIR="$REPO_ROOT/dist"
STAGE_DIR="$DIST_DIR/stage-macos-$ARCH"
APP_BUNDLE="$STAGE_DIR/MyPassKey.app"
DMG_NAME="MyPassKey-v${VERSION}-macos-${ARCH}.dmg"
DMG_PATH="$DIST_DIR/$DMG_NAME"
SUMS_PATH="$DIST_DIR/SHA256SUMS-macos-${ARCH}.txt"

rm -rf "$STAGE_DIR" "$DMG_PATH"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

cp "$MAIN_BIN" "$APP_BUNDLE/Contents/MacOS/mypasskey"
cp "$HOST_BIN" "$APP_BUNDLE/Contents/MacOS/mypasskey-native-host"
chmod +x "$APP_BUNDLE/Contents/MacOS/mypasskey" "$APP_BUNDLE/Contents/MacOS/mypasskey-native-host"

cp -R "$REPO_ROOT/browser-extension" "$APP_BUNDLE/Contents/Resources/browser-extension"

# Build macOS .icns from assets/logo.png (2048x2048) using built-in sips + iconutil
ICONSET_DIR="$DIST_DIR/AppIcon-${ARCH}.iconset"
rm -rf "$ICONSET_DIR"
mkdir -p "$ICONSET_DIR"
SRC_PNG="$REPO_ROOT/assets/logo.png"
if [[ ! -f "$SRC_PNG" ]]; then
  SRC_PNG="$REPO_ROOT/assets/logo_256.png"
fi
sips -z 16 16     "$SRC_PNG" --out "$ICONSET_DIR/icon_16x16.png"      >/dev/null
sips -z 32 32     "$SRC_PNG" --out "$ICONSET_DIR/icon_16x16@2x.png"   >/dev/null
sips -z 32 32     "$SRC_PNG" --out "$ICONSET_DIR/icon_32x32.png"      >/dev/null
sips -z 64 64     "$SRC_PNG" --out "$ICONSET_DIR/icon_32x32@2x.png"   >/dev/null
sips -z 128 128   "$SRC_PNG" --out "$ICONSET_DIR/icon_128x128.png"    >/dev/null
sips -z 256 256   "$SRC_PNG" --out "$ICONSET_DIR/icon_128x128@2x.png" >/dev/null
sips -z 256 256   "$SRC_PNG" --out "$ICONSET_DIR/icon_256x256.png"    >/dev/null
sips -z 512 512   "$SRC_PNG" --out "$ICONSET_DIR/icon_256x256@2x.png" >/dev/null
sips -z 512 512   "$SRC_PNG" --out "$ICONSET_DIR/icon_512x512.png"    >/dev/null
sips -z 1024 1024 "$SRC_PNG" --out "$ICONSET_DIR/icon_512x512@2x.png" >/dev/null
iconutil -c icns "$ICONSET_DIR" -o "$APP_BUNDLE/Contents/Resources/AppIcon.icns"
rm -rf "$ICONSET_DIR"

cat > "$APP_BUNDLE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>MyPassKey</string>
  <key>CFBundleExecutable</key>
  <string>mypasskey</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>com.udavinwijesundara.mypasskey</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>MyPassKey</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${BUILD_NUMBER}</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSHumanReadableCopyright</key>
  <string>Copyright © 2026 Udavin Wijesundara</string>
</dict>
</plist>
PLIST

# Ad-hoc sign so Apple Silicon macOS runs the bundle cleanly after Gatekeeper approval
codesign --force --deep --sign - "$APP_BUNDLE" || true

ln -s /Applications "$STAGE_DIR/Applications"

cat > "$STAGE_DIR/QUICK_START.txt" <<TXT
MyPassKey v${VERSION} (Build ${BUILD_NUMBER}) — Encrypted Password Manager (macOS ${ARCH})
=====================================================================
Copyright © 2026 Developed by Udavin Wijesundara (https://udavinwijesundara.com)

INSTALLING ON MACOS
-------------------
1. Drag MyPassKey.app into the Applications folder.
2. On first launch, because MyPassKey is an independent open-source release without a
   paid Apple Developer ID notarization certificate, macOS Gatekeeper may warn that
   the app is from an unidentified developer:
   - Right-click (or Control-click) MyPassKey.app -> Open -> Open, OR
   - Run in Terminal: xattr -dr com.apple.quarantine /Applications/MyPassKey.app

BROWSER EXTENSION
-----------------
- The browser extension is bundled inside:
  /Applications/MyPassKey.app/Contents/Resources/browser-extension
- Open MyPassKey -> Settings -> Browser extension -> Register for Chrome, Edge & Firefox.
TXT

for attempt in 1 2 3; do
  if hdiutil create \
    -volname "MyPassKey v${VERSION}" \
    -srcfolder "$STAGE_DIR" \
    -ov \
    -format UDZO \
    "$DMG_PATH"; then
    break
  fi
  if [[ "$attempt" -eq 3 ]]; then
    echo "hdiutil create failed after 3 attempts" >&2
    exit 1
  fi
  sleep 2
done

DMG_HASH="$(shasum -a 256 "$DMG_PATH" | awk '{print $1}')"
printf "%s  %s\n" "$DMG_HASH" "$DMG_NAME" > "$SUMS_PATH"

rm -rf "$STAGE_DIR"
echo "Packaged macOS ($ARCH): $DMG_PATH  SHA-256=$DMG_HASH"
