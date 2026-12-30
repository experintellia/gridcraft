#!/usr/bin/env bash
# Fails if a built .xdc carries the ArtCraft logo, the Discord link or getartcraft.com, or lacks the
# licence files. Upstream's brand terms ask modified versions to drop the logo and mark, and an
# upstream merge can bring them back.
#
# Usage: packaging/webxdc/check-branding.sh <app.xdc>      (packaging/webxdc/package.sh runs it)
set -euo pipefail
XDC="${1:?usage: check-branding.sh <app.xdc>}"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
unzip -q "$XDC" -d "$TMP"
# The wasm travels gzipped: look inside it too.
find "$TMP" -name '*.gz' -exec gunzip {} +

fail=0
found() { # <what> <grep options and pattern…>
  local what="$1" files status=0
  shift
  files=$(cd "$TMP" && LC_ALL=C grep -rla "$@" .) || status=$?
  # 1 is "nothing found"; anything else means the search itself broke (a grep without -P, say).
  [ "$status" -le 1 ] || { echo "error: couldn't search for $what" >&2; fail=1; }
  [ -z "$files" ] || { echo "error: $what in: ${files//$'\n'/ }" >&2; fail=1; }
}
found "getartcraft.com" -iF 'getartcraft'
found "a Discord link" -iE 'discord\.(gg|com)|discordapp\.com'
# The mark's outline, which is also the first glyph of the wordmark, and the brand file names.
found "the ArtCraft logo (SVG)" -F 'M104.28,49.49L81.55,0'
found "an ArtCraft brand file" -iE 'artcraft-(logo|mark)'
# 24 bytes of image data from each upstream PNG: logo, logo-white, mark, mark-black.
for png in 80c406b0015cd718326949679c98f8da7bce35e7dd0b0000 6132106cab25b5a4ebaa4a708099045b56779f73eee7ae02 \
  9f84ea67fd5cd718fb55929dbcd97150d59af7ba9f675601 b29b5bbd0c013c8f0c8038776f82b6045b5f14f17170ceef; do
  found "the ArtCraft logo (PNG)" -P "$(sed 's/../\\x&/g' <<<"$png")"
done

for f in LICENSE-MIT LICENSE-APACHE NOTICE ATTRIBUTION.md; do
  [ -s "$TMP/$f" ] || { echo "error: $f missing from the package" >&2; fail=1; }
done
# NOTICE carries the licence texts of the fonts egui builds in.
for font in 'UBUNTU FONT LICENCE' 'SIL OPEN FONT LICENSE' 'BITSTREAM VERA LICENSE'; do
  grep -qF "$font" "$TMP/NOTICE" 2>/dev/null || { echo "error: NOTICE lacks the $font" >&2; fail=1; }
done
[ "$fail" -eq 0 ] || exit 1
echo "$XDC: no ArtCraft logo or links, licences included"
