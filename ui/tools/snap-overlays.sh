#!/bin/bash
# Headless snapshots of the overlays (menus, popovers, dialogs, toasts, tooltips) and the shell's own: the agent
# picker, the chats list and the settings dialog. Same needs as snap.sh.
#   ui/tools/snap-overlays.sh <out dir>
set -uo pipefail
UI="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:?out dir}"
BIN="${ZGX_BIN:-$HOME/Projects/kite-target/wt-ui/tools/bin}"
mkdir -p "$OUT"
ZGX_OFFSCREEN=1 "$BIN/zgx-run" --inspect "$UI/gallery.luau" kit >/tmp/kite-gallery.log 2>&1 &
PID=$!
trap 'kill $PID 2>/dev/null' EXIT
i() { "$BIN/zgx" inspect --app $PID "$@"; }
for _ in $(seq 1 50); do i windows >/dev/null 2>&1 && break; sleep 0.2; done
i sleep 500 >/dev/null
i click '#menu-trigger' >/dev/null; i sleep 300 >/dev/null; i snapshot 'role:menu' --out "$OUT/kit-menu.png"; i key Escape >/dev/null
i click '#pop-trigger' >/dev/null; i sleep 300 >/dev/null; i snapshot 'role:dialog "Popover"' --out "$OUT/kit-popover.png"; i key Escape >/dev/null
i click '#toast-trigger' >/dev/null; i sleep 400 >/dev/null; i snapshot 'role:status' --out "$OUT/kit-toast.png"
i click '#dialog-trigger' >/dev/null; i sleep 400 >/dev/null; i snapshot 'role:dialog "Delete this chat?"' --out "$OUT/kit-dialog.png"; i key Escape >/dev/null
i hover '"Hover me"' >/dev/null; i sleep 900 >/dev/null; i snapshot 'role:dialog "Tooltip"' --out "$OUT/kit-tooltip.png"
i set gallery_entry '"shell"' >/dev/null; i sleep 600 >/dev/null
i click '"Claude Code"' >/dev/null; i sleep 300 >/dev/null; i snapshot 'role:menu' --out "$OUT/shell-agent-picker.png"; i key Escape >/dev/null
i click 'role:button "Chats"' >/dev/null; i sleep 300 >/dev/null; i snapshot 'role:dialog "Chats"' --out "$OUT/shell-chats.png"; i key Escape >/dev/null
i command settings >/dev/null; i sleep 500 >/dev/null; i snapshot 'role:dialog "Settings"' --out "$OUT/shell-settings.png"
i errors
