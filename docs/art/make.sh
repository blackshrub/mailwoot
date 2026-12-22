#!/bin/sh
# Makes the pictures of the README: light and dark, wide and for a phone. Needs Chromium and cwebp.
# usage: docs/art/make.sh hero 1792x1120 1080x1240 <window.png>
#        docs/art/make.sh likeness 1792x1040 1080x1990 <webkit.png> <ours.png> <litehtml.png> <blitz.png>
#        docs/art/make.sh numbers 1792x660 1080x1330
#        docs/art/make.sh closer 1792x1120 1080x1850 <window.png>
#        docs/art/make.sh wall 1792x860 1080x1000 <m0.jpg ... m39.jpg>
set -e
here=$(cd "$(dirname "$0")" && pwd); name=$1; wide=$2; narrow=$3; shift 3
room=$(mktemp -d); trap 'rm -rf "$room"' EXIT
mkdir -p "$room/art" "$room/images"; cp "$here/funnel-display.woff2" "$room/art"; cp "$here/../images/icon.png" "$room/images"; [ $# = 0 ] || cp "$@" "$room/art"
one() {
  sed "s/<meta charset=\"utf-8\">/&<script>document.documentElement.className = \"$1 $2\"<\/script>/" "$here/$name.html" >"$room/art/$1$2.html"
  # The window of the browser is larger than the page, because the browser keeps a strip for itself.
  "${CHROMIUM:-chromium}" --headless --no-sandbox --disable-gpu --hide-scrollbars --allow-file-access-from-files --user-data-dir="$room/$1$2" --virtual-time-budget=3000 \
    --window-size=1800,2200 --screenshot="$room/$1$2.png" "file://$room/art/$1$2.html" >/dev/null 2>&1
  cwebp -quiet -q 90 -crop 0 0 ${3%x*} ${3#*x} "$room/$1$2.png" -o "$here/../images/$name$4-$1.webp"
}
for look in light dark; do one $look wide $wide "" & one $look narrow $narrow -narrow & done
wait
