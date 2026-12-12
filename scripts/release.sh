#!/bin/bash
# Release Kite: build the app and its disk image, sign the update feed with the release key, and upload both
# to the download bucket. Kite reads the feed (crates/kite-app/src/update.rs) and offers the new version.
#
#   scripts/release.sh ["one line of notes"]
#
# The version is the workspace's (Cargo.toml): raise it first, or Kite won't see anything newer.
#   KEY     the release key (default ~/.kite-release/update-key.pk8; made once with `sign-update keygen`)
#   BUCKET  the R2 bucket (default kite-downloads), served at $BASE
#   BASE    where the bucket's files are public (default https://dl.khaisa.studio)
#   UPLOAD=0  build and sign only: the files stay in $TARGET/release-out
#   SIGN_ID the code signing identity (default: the Apple Development certificate, by its SHA-1). A signature that
#           stays the same across releases lets macOS remember "Always Allow" for the "Kite Safe Storage" keychain
#           item; an ad-hoc one changes every build, and the password prompt comes back after each update.
set -euo pipefail
export SIGN_ID="${SIGN_ID:-6D8E386B7ED73A18D095503E4D35B6B64E55C0B7}"
security find-identity -v -p codesigning | grep -q "$SIGN_ID" || { echo "no signing identity $SIGN_ID in the keychain"; exit 1; }
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${TARGET:-$HOME/Projects/kite-target}"
KEY="${KEY:-$HOME/.kite-release/update-key.pk8}"
BUCKET="${BUCKET:-kite-downloads}"
BASE="${BASE:-https://dl.khaisa.studio}"
NOTES="${1:-}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
OUT="$TARGET/release-out"

[ -f "$KEY" ] || { echo "no release key at $KEY"; exit 1; }
"$ROOT/scripts/bundle-macos.sh"
(cd "$ROOT" && CARGO_TARGET_DIR="$TARGET" cargo build --release -p kite-app --bin sign-update)

rm -rf "$OUT" && mkdir -p "$OUT"
cp "$TARGET/Kite-$VERSION.dmg" "$OUT/Kite-$VERSION.dmg"
SHA="$(shasum -a 256 "$OUT/Kite-$VERSION.dmg" | cut -d' ' -f1)"
SIGNATURE="$("$TARGET/release/sign-update" sign "$KEY" "$VERSION" "$SHA")"
VERSION="$VERSION" URL="$BASE/kite/Kite-$VERSION.dmg" SHA="$SHA" SIGNATURE="$SIGNATURE" NOTES="$NOTES" python3 -I -c '
import json, os
e = os.environ
print(json.dumps({"version": e["VERSION"], "url": e["URL"], "sha256": e["SHA"], "signature": e["SIGNATURE"], "notes": e["NOTES"]}, indent=2))
' > "$OUT/latest.json"
echo "Kite $VERSION: $OUT"

[ "${UPLOAD:-1}" = 1 ] || exit 0
# The versioned image first, the feed last: Kite never reads a feed whose image isn't there yet.
# Kite.dmg is the same image under the name the landing page links to.
npx --yes wrangler r2 object put "$BUCKET/kite/Kite-$VERSION.dmg" --file "$OUT/Kite-$VERSION.dmg" --remote
npx --yes wrangler r2 object put "$BUCKET/kite/Kite.dmg" --file "$OUT/Kite-$VERSION.dmg" --remote
npx --yes wrangler r2 object put "$BUCKET/kite/latest.json" --file "$OUT/latest.json" --content-type application/json --cache-control "max-age=60" --remote
echo "released: $BASE/kite/latest.json"
