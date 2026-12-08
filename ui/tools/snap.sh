#!/bin/bash
# Headless snapshots of gallery entries over the mock host (no Rust, no window shown).
#   ui/tools/snap.sh <out dir> [entry…]      (all entries when none given)
# Needs zgx-run and zgx on PATH or in $ZGX_BIN (cargo install zgx-run --features inspect; zgx-script --bin zgx).
set -euo pipefail
UI="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:?out dir}"; shift
BIN="${ZGX_BIN:-$HOME/Projects/kite-target/tools/bin}"
mkdir -p "$OUT"
ENTRIES=("$@")
if [ ${#ENTRIES[@]} -eq 0 ]; then
  ENTRIES=(shell panel panel:empty panel:streaming panel:error approval:read approval:write_in_project
    approval:write_outside approval:shell approval:shell_destructive approval:send approval:pay approval:card approval:signin
    approval:browse settings settings:providers settings:permissions settings:full settings:mcp settings:import
    shell:hidden shell:peek shell:full sidebar kit
    panel:running panel:project panel:subagents panel:rich panel:takeover panel:summary panel:working panel:dictation
    panel:newproject approval:click_preview approval:write_config approval:read_outside approval:script approval:request
    approval:kite_settings approval:tasks settings:general settings:automations settings:skills settings:memory settings:risky
    panel:context panel:mention panel:selection activity activity:empty panel:timeline settings:passwords page:autofill
    page:savelogin settings:awareness settings:awareness-off settings:computer approval:computer panel:computer activity:computer newtab newtab:agent palette palette:query
    fullscreen fullscreen:subagents panel:subagents-live
    sidebar:resize sidebar:bookmarks pop:extensions sidebar:w160 sidebar:w180 sidebar:w200 sidebar:w210 sidebar:w240 sidebar:w264 sidebar:w320 sidebar:w480 sidebar:collapsing pop:more pop:spaces
    dnd:group dnd:pinned dnd:split dnd:split-left dnd:split3 page:splitnew sidebar:split2 sidebar:split3 sidebar:splitpinned sidebar:pinclosed
    panel:working-run panel:question panel:form panel:card panel:control page:control-bar fullscreen:working pop:project-menu sidebar:working-pill
    kit:menu kit:popover kit:dialog kit:toast kit:tooltip pop:extensions-manage
    settings:profiles settings:shortcuts settings:appearance settings:spaces settings:tabs settings:performance
    settings:extensions settings:privacy settings:private settings:bin settings:developer settings:about settings:search
    settings:assistant settings:models settings:capabilities settings:checks settings:memory-file settings:memory-configure
    settings:memory-history
    import:welcome import:browsers import:profiles import:review import:progress import:done import:safari-fda
    wizard:browsers wizard:profiles wizard:review wizard:progress wizard:done wizard:safari-fda
    shell:light sidebar:light kit:light newtab:light palette:light panel:light approval:shell:light settings:general:light
    settings:permissions:light fullscreen:light import:browsers:light)
fi
ZGX_OFFSCREEN=1 "$BIN/zgx-run" --inspect "$UI/gallery.luau" "${ENTRIES[0]}" >"$OUT/gallery.log" 2>&1 &
PID=$!
trap 'kill $PID 2>/dev/null' EXIT
for _ in $(seq 1 50); do "$BIN/zgx" inspect --app $PID windows >/dev/null 2>&1 && break; sleep 0.2; done
for e in "${ENTRIES[@]}"; do
  "$BIN/zgx" inspect --app $PID set gallery_entry "\"$e\"" >/dev/null
  "$BIN/zgx" inspect --app $PID sleep 900 >/dev/null
  "$BIN/zgx" inspect --app $PID snapshot '#stage' --out "$OUT/${e//:/-}.png"
done
"$BIN/zgx" inspect --app $PID errors || true
