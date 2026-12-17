#!/usr/bin/env bash
set -euo pipefail

VERSION=""
BUILD_NUMBER=""
BIN_DIR=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) VERSION="$2"; shift 2 ;;
    --build) BUILD_NUMBER="$2"; shift 2 ;;
    --bin-dir) BIN_DIR="$2"; shift 2 ;;
    *) echo "Unknown argument: $1" >&2; exit 1 ;;
  esac
done

if [[ -z "$VERSION" || -z "$BUILD_NUMBER" || -z "$BIN_DIR" ]]; then
  echo "Usage: $0 --version <X.Y.Z> --build <N> --bin-dir <path>" >&2
  exit 1
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

MAIN_BIN="$BIN_DIR/mypasskey"
HOST_BIN="$BIN_DIR/mypasskey-native-host"
if [[ ! -f "$MAIN_BIN" ]]; then echo "Missing binary: $MAIN_BIN" >&2; exit 1; fi
if [[ ! -f "$HOST_BIN" ]]; then echo "Missing binary: $HOST_BIN" >&2; exit 1; fi

DIST_DIR="$REPO_ROOT/dist"
PKG_NAME="MyPassKey-v${VERSION}-linux-x64"
STAGE_DIR="$DIST_DIR/$PKG_NAME"
TAR_NAME="${PKG_NAME}.tar.gz"
TAR_PATH="$DIST_DIR/$TAR_NAME"
DEB_NAME="MyPassKey-${VERSION}-amd64.deb"
DEB_PATH="$DIST_DIR/$DEB_NAME"
DEB_STAGE="$DIST_DIR/stage-deb"
SUMS_PATH="$DIST_DIR/SHA256SUMS-linux-x64.txt"

rm -rf "$STAGE_DIR" "$TAR_PATH" "$DEB_STAGE" "$DEB_PATH"
mkdir -p "$STAGE_DIR"

cp "$MAIN_BIN" "$STAGE_DIR/mypasskey"
cp "$HOST_BIN" "$STAGE_DIR/mypasskey-native-host"
chmod +x "$STAGE_DIR/mypasskey" "$STAGE_DIR/mypasskey-native-host"
cp "$REPO_ROOT/assets/logo_256.png" "$STAGE_DIR/mypasskey.png"
cp -R "$REPO_ROOT/browser-extension" "$STAGE_DIR/browser-extension"

cat > "$STAGE_DIR/mypasskey.desktop" <<DESKTOP
[Desktop Entry]
Name=MyPassKey
Comment=Fast, local-first encrypted password manager
Exec=mypasskey
Icon=mypasskey
Terminal=false
Type=Application
Categories=Utility;Security;
StartupWMClass=MyPassKey
DESKTOP

cat > "$STAGE_DIR/install.sh" <<'INSTALLSH'
#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/256x256/apps" "$HOME/.local/share/mypasskey"
install -m 0755 "$SCRIPT_DIR/mypasskey" "$HOME/.local/bin/mypasskey"
install -m 0755 "$SCRIPT_DIR/mypasskey-native-host" "$HOME/.local/bin/mypasskey-native-host"
install -m 0644 "$SCRIPT_DIR/mypasskey.png" "$HOME/.local/share/icons/hicolor/256x256/apps/mypasskey.png"
rm -rf "$HOME/.local/share/mypasskey/browser-extension"
cp -R "$SCRIPT_DIR/browser-extension" "$HOME/.local/share/mypasskey/browser-extension"
sed "s|^Exec=.*|Exec=$HOME/.local/bin/mypasskey|" "$SCRIPT_DIR/mypasskey.desktop" > "$HOME/.local/share/applications/mypasskey.desktop"
chmod 0644 "$HOME/.local/share/applications/mypasskey.desktop"
echo "Installed MyPassKey to $HOME/.local/bin/mypasskey"
echo "Browser extension copied to $HOME/.local/share/mypasskey/browser-extension"
INSTALLSH
chmod +x "$STAGE_DIR/install.sh"

cat > "$STAGE_DIR/QUICK_START.txt" <<TXT
MyPassKey v${VERSION} (Build ${BUILD_NUMBER}) — Encrypted Password Manager (Linux x64)
=====================================================================
Copyright © 2026 Developed by Udavin Wijesundara (https://udavinwijesundara.com)

RUNNING PORTABLY
----------------
  ./mypasskey

INSTALLING FOR CURRENT USER (Desktop Menu + Icon)
-------------------------------------------------
  ./install.sh

BROWSER EXTENSION
-----------------
- Keep mypasskey-native-host next to the mypasskey binary.
- Load the bundled browser-extension/ folder in Chrome, Edge, or Firefox.
- Open MyPassKey -> Settings -> Browser extension -> Register for Chrome, Edge & Firefox.
TXT

tar -C "$DIST_DIR" -czf "$TAR_PATH" "$PKG_NAME"

# Build Debian/Ubuntu .deb package
mkdir -p \
  "$DEB_STAGE/DEBIAN" \
  "$DEB_STAGE/usr/bin" \
  "$DEB_STAGE/usr/share/mypasskey" \
  "$DEB_STAGE/usr/share/applications" \
  "$DEB_STAGE/usr/share/icons/hicolor/256x256/apps"

install -m 0755 "$MAIN_BIN" "$DEB_STAGE/usr/bin/mypasskey"
install -m 0755 "$HOST_BIN" "$DEB_STAGE/usr/bin/mypasskey-native-host"
cp -R "$REPO_ROOT/browser-extension" "$DEB_STAGE/usr/share/mypasskey/browser-extension"
install -m 0644 "$REPO_ROOT/assets/logo_256.png" "$DEB_STAGE/usr/share/icons/hicolor/256x256/apps/mypasskey.png"
install -m 0644 "$STAGE_DIR/mypasskey.desktop" "$DEB_STAGE/usr/share/applications/mypasskey.desktop"

cat > "$DEB_STAGE/DEBIAN/control" <<CONTROL
Package: mypasskey
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: amd64
Maintainer: Udavin Wijesundara <https://udavinwijesundara.com>
Depends: libgtk-3-0, libxkbcommon0, libxcb1, libgl1
Homepage: https://udavinw.github.io/MyPassKey/
Description: Fast, local-first encrypted desktop password manager
 MyPassKey is a pure-Rust, offline-first password manager encrypted locally
 with Argon2id and AES-256-GCM, featuring browser extension Native Messaging,
 password history, Diceware passphrases, and Vault Health monitoring.
CONTROL

dpkg-deb --build --root-owner-group "$DEB_STAGE" "$DEB_PATH"

TAR_HASH="$(sha256sum "$TAR_PATH" | awk '{print $1}')"
DEB_HASH="$(sha256sum "$DEB_PATH" | awk '{print $1}')"
{
  printf "%s  %s\n" "$TAR_HASH" "$TAR_NAME"
  printf "%s  %s\n" "$DEB_HASH" "$DEB_NAME"
} > "$SUMS_PATH"

rm -rf "$STAGE_DIR" "$DEB_STAGE"
echo "Packaged Linux x64:"
echo "  Tarball : $TAR_PATH  SHA-256=$TAR_HASH"
echo "  Debian  : $DEB_PATH  SHA-256=$DEB_HASH"
