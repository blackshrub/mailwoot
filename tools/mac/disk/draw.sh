#!/bin/sh
# Draws the ground of the window of Mailwoot.dmg with Chrome, once for each kind of screen. usage: tools/mac/disk/draw.sh
set -e
cd "$(dirname "$0")"
for of in 1: 2:@2x; do
  "${CHROME:-google-chrome}" --headless=new --no-sandbox --disable-gpu --hide-scrollbars --window-size=660,460 --force-device-scale-factor="${of%%:*}" \
    --allow-file-access-from-files --virtual-time-budget=2000 --screenshot="$PWD/ground${of#*:}.png" "file://$PWD/window.html" >/dev/null 2>&1
done
