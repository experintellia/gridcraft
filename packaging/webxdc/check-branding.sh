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
# 12 bytes of image data from each upstream PNG: logo, logo-white, mark, mark-black.
for png in '\x80\xc4\x06\xb0\x01\x5c\xd7\x18\x32\x69\x49\x67' \
  '\x61\x32\x10\x6c\xab\x25\xb5\xa4\xeb\xaa\x4a\x70' \
  '\x9f\x84\xea\x67\xfd\x5c\xd7\x18\xfb\x55\x92\x9d' \
  '\xb2\x9b\x5b\xbd\x0c\x01\x3c\x8f\x0c\x80\x38\x77'; do
  found "the ArtCraft logo (PNG)" -P "$png"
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
