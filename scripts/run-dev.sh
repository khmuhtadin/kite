#!/bin/bash
# Bundle and launch Kite with the checkout's ui/ (hot reload) and the debug
# driver on (crates/kite-app/src/debug.rs). Logs go to /tmp/kite.log.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${TARGET:-$HOME/Projects/kite-target}"
pkill -f "Kite.app/Contents/MacOS/Kite" 2>/dev/null && sleep 1 || true
pkill -9 -f "Kite.app/Contents" 2>/dev/null || true
"$ROOT/scripts/bundle-macos.sh" >/dev/null
rm -f /tmp/kite.log
open --env KITE_DEBUG=1 --env KITE_UI="$ROOT/ui" --stdout /tmp/kite.log --stderr /tmp/kite.log "$TARGET/Kite.app"
