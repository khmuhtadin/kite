#!/bin/bash
# Bundle and launch Kite with the checkout's ui/ (hot reload) and the debug
# driver on (crates/kite-app/src/debug.rs). Logs go to /tmp/kite.log.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${TARGET:-$HOME/Projects/kite-target}"
# Quit a running one (debug driver), else kill it.
if pgrep -f "Kite.app/Contents/MacOS/Kite" >/dev/null; then
  echo quit > /tmp/kite-cmd
  sleep 2
  pkill -9 -f "Kite.app/Contents" 2>/dev/null || true
fi
"$ROOT/scripts/bundle-macos.sh" >/dev/null
rm -f /tmp/kite.log
# KITE_IN_PROCESS_GPU=1 keeps page layers in-process so `snap` captures them.
open --env KITE_DEBUG=1 ${KITE_IN_PROCESS_GPU:+--env KITE_IN_PROCESS_GPU=1} --env KITE_UI="$ROOT/ui" --stdout /tmp/kite.log --stderr /tmp/kite.log "$TARGET/Kite.app"
