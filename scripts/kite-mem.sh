#!/bin/bash
# Memory of a running Kite: every process of the bundle with its role, RSS
# and footprint (what Activity Monitor shows as Memory), and the sums.
#   scripts/kite-mem.sh
TARGET="${TARGET:-$HOME/Projects/kite-target}"
APP="${KITE_APP:-$TARGET/Kite.app}"
pids=$(pgrep -f "$APP/Contents/")
[ -n "$pids" ] || { echo "Kite is not running"; exit 1; }
rss_sum=0; fp_sum=0
printf '%7s %8s %8s  %s\n' PID RSS_MB FP_MB PROCESS
for pid in $pids; do
  rss=$(ps -o rss= -p "$pid" | tr -d ' ')
  [ -n "$rss" ] || continue
  fp=$(footprint -f bytes "$pid" 2>/dev/null | sed -nE 's/.*Footprint: ([0-9]+) B.*/\1/p' | head -1)
  fp=$(( ${fp:-0} / 1048576 ))
  name=$(ps -o command= -p "$pid" | sed -E 's|.*/MacOS/([^-]*[^ -]).*--type=([a-z-]+).*|\1 [\2]|; s|.*/MacOS/(Kite)( .*)?$|\1 [browser]|')
  printf '%7s %8s %8s  %s\n' "$pid" "$((rss / 1024))" "${fp:-0}" "$name"
  rss_sum=$((rss_sum + rss / 1024)); fp_sum=$((fp_sum + ${fp:-0}))
done
printf '%7s %8s %8s  %s\n' "" "$rss_sum" "$fp_sum" total
