#!/bin/bash
# Several agents share this Mac; only one Kite may run at a time.
#   scripts/kite-lock.sh take <who>   # waits until free (max 20 min), then holds it
#   scripts/kite-lock.sh drop         # quit Kite first, then drop
L=/tmp/kite-run.lock
case "$1" in
  take) for _ in $(seq 1 1200); do mkdir "$L" 2>/dev/null && { echo "$2" > "$L/owner"; exit 0; }; sleep 1; done
        echo "lock held by $(cat $L/owner 2>/dev/null)"; exit 1 ;;
  drop) rm -rf "$L" ;;
esac
