#!/bin/bash
# Bundle and launch Kite with the checkout's ui/ (hot reload) and the debug
# driver on (crates/kite-app/src/debug.rs). Logs go to /tmp/kite.log.
# Only one Kite may run at a time (shared profile): hold /tmp/kite-run.lock
# (mkdir) while it runs, see scripts/kite-lock.sh. KITE_APP picks the bundle path.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${TARGET:-$HOME/Projects/kite-target}"
export KITE_APP="${KITE_APP:-$TARGET/Kite.app}"
if pgrep -f "$KITE_APP/Contents/MacOS/Kite" >/dev/null; then
  echo quit > /tmp/kite-cmd
  sleep 2
  pkill -9 -f "$KITE_APP/Contents" 2>/dev/null || true
fi
DMG=0 "$ROOT/scripts/bundle-macos.sh" >/dev/null
rm -f /tmp/kite.log
# KITE_IN_PROCESS_GPU=1 keeps page layers in-process so `snap` captures them.
open -n --env KITE_DEBUG=1 ${KITE_IN_PROCESS_GPU:+--env KITE_IN_PROCESS_GPU=1} --env KITE_UI="$ROOT/ui" --stdout /tmp/kite.log --stderr /tmp/kite.log "$KITE_APP"
