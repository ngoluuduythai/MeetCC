#!/usr/bin/env bash
# Build a self-contained Apple Silicon MeetCC .app and UDZO .dmg.
# Usage: scripts/package-macos-arm64.sh [version]
# Version defaults to workspace.package.version in Cargo.toml (for example 0.1.0).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "package-macos-arm64.sh must run on macOS." >&2
  exit 1
fi

default_version() {
  awk '
    $0 == "[workspace.package]" { in_pkg = 1; next }
    /^\[/ { in_pkg = 0 }
    in_pkg && $1 == "version" {
      gsub(/"/, "", $3)
      print $3
      exit
    }
  ' "$ROOT/Cargo.toml"
}

VERSION="${1:-}"
if [[ -z "$VERSION" ]]; then
  VERSION="$(default_version)"
fi
VERSION="${VERSION#v}"
if [[ -z "$VERSION" ]]; then
  echo "Could not determine package version." >&2
  exit 1
fi

TARGET="aarch64-apple-darwin"
HOST_OS="$(uname -s)"
HOST_ARCH="$(uname -m)"
if [[ "$HOST_OS" == "Darwin" && "$HOST_ARCH" == "arm64" ]]; then
  echo "Building native Apple Silicon release binaries"
  cargo build --release -p meetcc-gui -p meetcc
  BIN_DIR="$ROOT/target/release"
else
  echo "Cross-compiling release binaries for $TARGET"
  rustup target add "$TARGET"
  cargo build --release --target "$TARGET" -p meetcc-gui -p meetcc
  BIN_DIR="$ROOT/target/$TARGET/release"
fi

GUI_BIN="$BIN_DIR/meetcc-gui"
CLI_BIN="$BIN_DIR/meetcc"
ICON_ICNS="$ROOT/assets/AppIcon.icns"
if [[ ! -x "$GUI_BIN" || ! -x "$CLI_BIN" ]]; then
  echo "Release binaries were not produced in $BIN_DIR" >&2
  exit 1
fi
if [[ ! -f "$ICON_ICNS" ]]; then
  echo "Missing app icon: $ICON_ICNS" >&2
  exit 1
fi

DIST="$ROOT/dist"
APP="$DIST/MeetCC.app"
DMG_NAME="MeetCC-v${VERSION}-macos-arm64.dmg"
DMG_PATH="$DIST/$DMG_NAME"
STAGE="$DIST/dmg-root"

rm -rf "$APP" "$STAGE" "$DMG_PATH" "$DIST/SHA256SUMS.txt"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$STAGE"

cp "$GUI_BIN" "$APP/Contents/MacOS/meetcc-gui"
cp "$CLI_BIN" "$APP/Contents/MacOS/meetcc"
chmod 755 "$APP/Contents/MacOS/meetcc-gui" "$APP/Contents/MacOS/meetcc"
cp "$ROOT/LICENSE" "$APP/Contents/Resources/LICENSE"
cp "$ROOT/README.md" "$APP/Contents/Resources/README.md"
cp "$ICON_ICNS" "$APP/Contents/Resources/AppIcon.icns"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>MeetCC</string>
  <key>CFBundleDisplayName</key>
  <string>MeetCC</string>
  <key>CFBundleIdentifier</key>
  <string>com.github.ngoluuduythai.meetcc</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleExecutable</key>
  <string>meetcc-gui</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>LSMinimumSystemVersion</key>
  <string>14.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSMicrophoneUsageDescription</key>
  <string>MeetCC records meeting audio so TinyASR can produce local closed captions on this Mac.</string>
</dict>
</plist>
EOF

if command -v plutil >/dev/null 2>&1; then
  plutil -lint "$APP/Contents/Info.plist"
fi

codesign --force --deep --sign - "$APP"

cp -R "$APP" "$STAGE/MeetCC.app"
cp "$CLI_BIN" "$STAGE/meetcc"
chmod 755 "$STAGE/meetcc"
ln -s /Applications "$STAGE/Applications"

cat > "$STAGE/README.txt" <<EOF
MeetCC ${VERSION} — Apple Silicon, macOS 14.0 or newer

Install
1. Drag MeetCC.app into Applications.
2. Open MeetCC from Applications. The first launch may need approval under
   System Settings → Privacy & Security because this build is ad-hoc signed
   and not notarized by Apple.
3. Grant microphone access when macOS asks. MeetCC records meeting audio so
   TinyASR can produce local closed captions.

CLI
The meetcc binary in this disk image is the daemon/CLI. From Terminal:
  ./meetcc --help
  ./meetcc daemon
  ./meetcc models download --model en-ru-uk

The desktop app also serves the local caption API at
ws://127.0.0.1:17890/v1/stream for the browser extension.

Verify this download:
  shasum -a 256 -c SHA256SUMS.txt
EOF

hdiutil create \
  -fs HFS+ \
  -volname "MeetCC ${VERSION}" \
  -format UDZO \
  -srcfolder "$STAGE" \
  -ov \
  "$DMG_PATH"
hdiutil verify "$DMG_PATH"

(
  cd "$DIST"
  shasum -a 256 "$DMG_NAME" > SHA256SUMS.txt
)

rm -rf "$STAGE"

echo "Wrote $DMG_PATH"
echo "Wrote $DIST/SHA256SUMS.txt"
