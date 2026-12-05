#!/bin/bash
# Download the CEF binary distribution matching the `cef` crate into
# $TARGET/cef (outside the repo; ~360 MB). Run once, and after bumping `cef`.
set -euo pipefail

TARGET="${TARGET:-$HOME/Projects/kite-target}"
REF="$TARGET/ref/cef-rs"

if [ ! -d "$REF" ]; then
  git clone --depth 1 https://github.com/tauri-apps/cef-rs "$REF"
fi
cd "$REF"
CARGO_TARGET_DIR="$TARGET" cargo run -q -p export-cef-dir -- --force "$TARGET/cef"
echo "$TARGET/cef"
