#!/bin/bash
# Build Kite.app (the main executable, the CEF framework, the four Chromium
# helper apps and the Luau UI), sign it inside out, and pack Kite-<version>.dmg.
#
#   scripts/bundle-macos.sh            # release build into $TARGET/Kite.app
#   PROFILE=debug scripts/bundle-macos.sh
#   DMG=0 scripts/bundle-macos.sh      # skip the disk image (run-dev does)
#   SIGN_ID="Apple Development: …" scripts/bundle-macos.sh
#
# SIGN_ID defaults to ad-hoc ("-"). An ad-hoc signature changes with every
# build, so macOS asks once per build whether Kite may read its "Kite Safe
# Storage" keychain item (the cookie encryption key); click Always Allow.
# With a real identity it asks at most once.
#
# Needs the CEF distribution at $CEF_PATH (scripts/fetch-cef.sh).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${TARGET:-$HOME/Projects/kite-target}"
export CARGO_TARGET_DIR="$TARGET" CEF_PATH="${CEF_PATH:-$TARGET/cef}"
PROFILE="${PROFILE:-release}"
APP="${KITE_APP:-$TARGET/Kite.app}"
SIGN_ID="${SIGN_ID:--}"
DMG="${DMG:-1}"
ID="dev.kite.browser"
VERSION="$(sed -nE 's/^version = "(.*)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
FRAMEWORK="Chromium Embedded Framework.framework"
ENT="$ROOT/scripts/entitlements"

[ -d "$CEF_PATH/$FRAMEWORK" ] || { echo "no CEF at $CEF_PATH (run scripts/fetch-cef.sh)"; exit 1; }

cd "$ROOT"
if [ "$PROFILE" = release ]; then
  cargo build --release -p kite-app
else
  cargo build -p kite-app
fi
BIN="$TARGET/$PROFILE"

plist() { # path executable identifier is-helper
  cat > "$1" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$2</string>
  <key>CFBundleDisplayName</key><string>$2</string>
  <key>CFBundleExecutable</key><string>$2</string>
  <key>CFBundleIdentifier</key><string>$3</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>15.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>LSEnvironment</key><dict><key>MallocNanoZone</key><string>0</string></dict>
  $( [ "$4" = 1 ] && echo '<key>LSUIElement</key><true/>' )
  $( [ "$4" = 0 ] && echo '<key>CFBundleIconFile</key><string>Kite.icns</string>
  <key>NSCameraUsageDescription</key><string>A website wants to use the camera.</string>
  <key>NSMicrophoneUsageDescription</key><string>Kite uses the microphone for dictation in the agent composer, and when a website asks for it.</string>
  <key>NSSpeechRecognitionUsageDescription</key><string>Kite turns your speech into text on this Mac (on-device) when you dictate to an agent.</string>
  <key>NSLocationUsageDescription</key><string>A website wants to know your location.</string>
  <key>NSBluetoothAlwaysUsageDescription</key><string>A website wants to use Bluetooth, for example to sign you in with a passkey on your phone.</string>
  <key>NSLocalNetworkUsageDescription</key><string>A website wants to reach a device on your local network.</string>
  <key>CFBundleURLTypes</key><array><dict>
    <key>CFBundleURLName</key><string>Web site URL</string>
    <key>CFBundleURLSchemes</key><array><string>http</string><string>https</string></array>
  </dict></array>' )
</dict>
</plist>
EOF
}

# Copies land on a new file: overwriting a signed binary in place leaves the
# kernel holding the old signature (launch then fails validation, -67030).
put() { rm -f "$2"; cp "$1" "$2"; }

mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Frameworks" "$APP/Contents/Resources"

# Main executable.
put "$BIN/kite" "$APP/Contents/MacOS/Kite"
plist "$APP/Contents/Info.plist" Kite "$ID" 0
put "$ROOT/brand/Kite.icns" "$APP/Contents/Resources/Kite.icns"

# CEF framework, without what Kite never loads: locales other than English
# and Indonesian, and SwiftShader (software WebGL when there is no GPU; every
# Mac Kite runs on has Metal).
rsync -a --delete --delete-excluded \
  --include 'en.lproj' --include 'en_[FMN]*.lproj' --include 'id.lproj' --include 'id_*.lproj' --exclude '*.lproj' \
  --exclude 'libvk_swiftshader.dylib' --exclude 'vk_swiftshader_icd.json' --exclude 'libvulkan.dylib' \
  "$CEF_PATH/$FRAMEWORK/" "$APP/Contents/Frameworks/$FRAMEWORK/"

# Helpers: one binary, one app per process kind. Chromium picks the app by
# name ("<helper> (Renderer)" …); each gets its own entitlements below.
for kind in "" " (GPU)" " (Renderer)" " (Alerts)"; do
  name="Kite Helper$kind"
  suffix="$(echo "$kind" | tr -d ' ()' | tr '[:upper:]' '[:lower:]')"
  helper="$APP/Contents/Frameworks/$name.app"
  mkdir -p "$helper/Contents/MacOS"
  put "$BIN/kite-helper" "$helper/Contents/MacOS/$name"
  plist "$helper/Contents/Info.plist" "$name" "$ID.helper${suffix:+.$suffix}" 1
done

# Luau UI.
rsync -a --delete --exclude '.DS_Store' "$ROOT/ui/" "$APP/Contents/Resources/ui/"

# Third-party licences.
rsync -a --delete "$ROOT/licenses/" "$APP/Contents/Resources/licenses/"

# Sign inside out (never --deep): the framework's libraries, the framework,
# each helper with its entitlements, then the app. With a real identity the
# executables get the hardened runtime (an ad-hoc one cannot have it: library
# validation would refuse the ad-hoc framework).
sign() { codesign --force --sign "$SIGN_ID" --timestamp=none "$@" 2>&1 | { grep -v 'replacing existing signature' || true; }; }
RUNTIME=""
[ "$SIGN_ID" = - ] || RUNTIME="--options runtime"
for lib in "$APP/Contents/Frameworks/$FRAMEWORK/Libraries/"*.dylib; do
  sign "$lib"
done
sign "$APP/Contents/Frameworks/$FRAMEWORK"
for kind in "" " (GPU)" " (Renderer)" " (Alerts)"; do
  suffix="$(echo "$kind" | tr -d ' ()' | tr '[:upper:]' '[:lower:]')"
  sign $RUNTIME --entitlements "$ENT/helper${suffix:+-$suffix}.plist" "$APP/Contents/Frameworks/Kite Helper$kind.app"
done
sign $RUNTIME --entitlements "$ENT/app.plist" "$APP"
codesign --verify --deep --strict "$APP"

if [ "$DMG" = 1 ]; then
  dmg="$(dirname "$APP")/Kite-$VERSION.dmg"
  rm -f "$dmg"
  # The usual installer window: Kite beside a shortcut to Applications, to drag one onto the other.
  # dmg-DS_Store holds the window size and the two icon positions (made once with the ds_store Python library).
  stage="$(mktemp -d)"
  cp -R "$APP" "$stage/Kite.app"
  ln -s /Applications "$stage/Applications"
  cp "$ROOT/scripts/dmg-DS_Store" "$stage/.DS_Store"
  hdiutil create -quiet -volname "Kite $VERSION" -srcfolder "$stage" -fs HFS+ -format ULFO -ov "$dmg"
  rm -rf "$stage"
  echo "$dmg"
fi
echo "$APP"
