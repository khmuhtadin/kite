#!/bin/bash
# Build Kite.app: the main executable, the CEF framework, the four Chromium
# helper apps and the Luau UI, ad-hoc signed.
#
#   scripts/bundle-macos.sh            # release build into $TARGET/Kite.app
#   PROFILE=debug scripts/bundle-macos.sh
#
# Needs the CEF distribution at $CEF_PATH (scripts/fetch-cef.sh).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${TARGET:-$HOME/Projects/kite-target}"
CEF_PATH="${CEF_PATH:-$TARGET/cef}"
PROFILE="${PROFILE:-release}"
APP="${KITE_APP:-$TARGET/Kite.app}"
ID="dev.kite.browser"
VERSION="0.1.0"
FRAMEWORK="Chromium Embedded Framework.framework"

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
  $( [ "$4" = 1 ] && echo '<key>LSUIElement</key><string>1</string>' )
  $( [ "$4" = 0 ] && echo '<key>NSCameraUsageDescription</key><string>A website wants to use the camera.</string>
  <key>NSMicrophoneUsageDescription</key><string>A website wants to use the microphone.</string>' )
</dict>
</plist>
EOF
}

mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Frameworks" "$APP/Contents/Resources"

# Main executable.
cp "$BIN/kite" "$APP/Contents/MacOS/Kite"
plist "$APP/Contents/Info.plist" Kite "$ID" 0

# CEF framework (rsync: only what changed after the first copy).
rsync -a --delete "$CEF_PATH/$FRAMEWORK/" "$APP/Contents/Frameworks/$FRAMEWORK/"

# Helpers: one binary, one app per process kind.
for kind in "" " (GPU)" " (Renderer)" " (Plugin)" " (Alerts)"; do
  name="Kite Helper$kind"
  suffix="$(echo "$kind" | tr -d ' ()' | tr '[:upper:]' '[:lower:]')"
  helper="$APP/Contents/Frameworks/$name.app"
  mkdir -p "$helper/Contents/MacOS"
  cp "$BIN/kite-helper" "$helper/Contents/MacOS/$name"
  plist "$helper/Contents/Info.plist" "$name" "$ID.helper${suffix:+.$suffix}" 1
done

# Luau UI.
rsync -a --delete --exclude '.DS_Store' "$ROOT/ui/" "$APP/Contents/Resources/ui/"

# Ad-hoc signature, inside out.
codesign --force --sign - "$APP/Contents/Frameworks/$FRAMEWORK" 2>/dev/null
for helper in "$APP/Contents/Frameworks/"*Helper*.app; do
  codesign --force --sign - "$helper" 2>/dev/null
done
codesign --force --sign - "$APP" 2>/dev/null

echo "$APP"
