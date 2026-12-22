#!/bin/sh
# MAIL_SERVER is the name in ~/.ssh/config of the machine that builds the app.
# Runs on the test Mac for about 4 minutes: what the app takes after the start, after 60 mails and out of sight, and how long
# eight starts take. Invented mail only, in a cache folder of its own. No other app is touched.
# One look at the memory. The second one also shows window pictures of our own, to see which kinds macOS takes. The third has no window.
pass() {
  name=$1; shift
  "$dir/Pulse Mail.app/Contents/MacOS/email" --data "$dir/data" --memory "$dir/results/$name.json" --proof "$dir/results/$name.png" "$@" 2>"$dir/results/$name.txt" &
  app=$!; n=0
  while [ ! -f "$dir/results/$name.json.ready" ] && kill -0 $app 2>/dev/null && [ $n -lt 50 ]; do sleep 1; n=$((n + 1)); done
  footprint $app >"$dir/results/$name-footprint.txt" 2>&1
  vmmap $app 2>&1 | grep -E 'IOSurface|IOAccelerator|CoreAnimation' >"$dir/results/$name-surfaces.txt"
  [ $name != memory ] || heap -s $app 2>&1 | head -80 >"$dir/results/heap.txt"
  while [ ! -f "$dir/results/$name.json.hidden" ] && kill -0 $app 2>/dev/null && [ $n -lt 100 ]; do sleep 1; n=$((n + 1)); done
  footprint $app >"$dir/results/$name-footprint-hidden.txt" 2>&1
  vmmap $app 2>&1 | grep -E 'IOSurface|IOAccelerator|CoreAnimation' >"$dir/results/$name-surfaces-hidden.txt"
  while kill -0 $app 2>/dev/null && [ $n -lt 110 ]; do sleep 1; n=$((n + 1)); done
  kill $app 2>/dev/null
}
main() {
  dir="$HOME/Library/Caches/local.email.trial/memory"
  rm -rf "$dir" && mkdir -p "$dir/results" || return 1
  ssh -T "${MAIL_SERVER:-build-server}" "cat /scratch/work/mail_app-out/PulseMail.tgz" </dev/null | tar -xzf - -C "$dir" || { echo "The test app could not be fetched from the server."; return 1; }
  plutil -replace CFBundleIdentifier -string local.email.trial "$dir/Pulse Mail.app/Contents/Info.plist"
  codesign --force -s - "$dir/Pulse Mail.app" 2>/dev/null
  echo "Filling in invented mail. Then a test window opens and closes by itself eleven times. About 4 minutes."
  "$dir/Pulse Mail.app/Contents/MacOS/email" --sample "$dir/data" --count 60000 2>"$dir/results/fill.txt" || return 1
  for i in 1 2 3 4 5 6 7 8; do
    open -n "$dir/Pulse Mail.app" --args --data "$dir/data" --measure "$dir/results/start-$i.json" --start-only; n=0
    while [ ! -f "$dir/results/start-$i.json" ] && [ $n -lt 40 ]; do sleep 0.25; n=$((n + 1)); done
    sleep 1
  done
  mkdir -p "$dir/results/shots"
  open -n "$dir/Pulse Mail.app" --args --data "$dir/data" --shots "$dir/results/shots"; n=0
  while [ ! -f "$dir/results/shots/search.png" ] && [ $n -lt 20 ]; do sleep 1; n=$((n + 1)); done
  sleep 1
  pass memory
  pass kinds --kinds "$dir/results/kinds.png"
  pass quiet --quiet
  COPYFILE_DISABLE=1 tar -czf - -C "$dir" results | ssh -T "${MAIL_SERVER:-build-server}" "cat >/scratch/work/mail_app-results/incoming && mv /scratch/work/mail_app-results/incoming /scratch/work/mail_app-results/memory-\$(date +%H%M%S).tgz" || { echo "The results could not be sent."; return 1; }
  rm -rf "$dir"
  echo "Done."
}
main
