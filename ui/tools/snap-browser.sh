#!/bin/bash
# Headless snapshots of the browser features over the mock host: the sidebar and page overlays (the stage), and
# the popovers (shield, boost, downloads, archive, space editor and menu) on their own.
#   ui/tools/snap-browser.sh <out dir> [entry…]
set -uo pipefail
UI="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:?out dir}"; shift
BIN="${ZGX_BIN:-$HOME/Projects/kite-target/tools/bin}"
mkdir -p "$OUT"
ENTRIES=("$@")
if [ ${#ENTRIES[@]} -eq 0 ]; then
  ENTRIES=(browser shell:light shell:compact page:split page:peek page:switcher page:dialog:alert page:dialog:confirm
    page:dialog:prompt page:dialog:beforeunload page:private page:locked page:zoom sidebar:tidying sidebar:light
    pop:shield pop:boost pop:downloads pop:archive pop:space pop:spacemenu)
fi
ZGX_OFFSCREEN=1 "$BIN/zgx-run" --inspect "$UI/gallery.luau" "${ENTRIES[0]}" >/tmp/kite-gallery.log 2>&1 &
PID=$!
trap 'kill $PID 2>/dev/null' EXIT
i() { "$BIN/zgx" inspect --app $PID "$@"; }
for _ in $(seq 1 50); do i windows >/dev/null 2>&1 && break; sleep 0.2; done
i sleep 600 >/dev/null
label() { case "$1" in pop:shield) echo "Ad blocking";; pop:boost) echo "Boost";; pop:downloads) echo "Downloads";;
  pop:archive) echo "Archive";; pop:space) echo "Edit Space";; esac; }
for e in "${ENTRIES[@]}"; do
  i set gallery_entry "\"$e\"" >/dev/null
  i sleep 1100 >/dev/null
  out="$OUT/${e//:/-}.png"
  case "$e" in
    pop:spacemenu) i snapshot 'role:menu' --out "$out" ;;
    pop:*) i snapshot "role:dialog \"$(label "$e")\"" --out "$out" ;;
    *) i snapshot '#stage' --out "$out" ;;
  esac
done
i errors || true
