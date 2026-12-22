#!/bin/sh
# MAIL_SERVER is the name in ~/.ssh/config of the machine that builds the app.
# Runs on the test Mac: fetches the trial app, lets it fill a folder with invented mail, measure itself for about four minutes, and sends the figures back.
# It works only in its own cache folder. No mail account, no setting and no other app is touched.
from=${MAIL_FROM:-/scratch/work/mail_app-out/PulseMail.tgz}
to=/scratch/work/mail_app-results
# 21 invented accounts on an invented Gmail that runs on the server for as long as this takes. The app reaches it with its real network code.
live() {
  echo "Now 21 invented accounts for about 90 seconds. If macOS asks about notifications, choose Allow: invented mail comes in every 10 seconds."
  pkill -f "$dir/Pulse Mail.app/Contents/MacOS/email"; sleep 1
  at=http://127.0.0.1:48123; mkdir -p "$dir/data2"
  echo "{\"installed\":{\"client_id\":\"trial\",\"client_secret\":\"trial\",\"auth_uri\":\"$at/auth\",\"token_uri\":\"$at/token\",\"api_uri\":\"$at\"}}" >"$dir/data2/google.json"
  keys=; for n in $(seq 0 20); do keys="$keys,\"user$n@mail.example\":\"key-$n\""; done
  echo "{${keys#,}}" >"$dir/keys.json"
  ssh -T -o ExitOnForwardFailure=yes -L 48123:127.0.0.1:48123 "${MAIL_SERVER:-build-server}" "timeout 180 /scratch/work/mail_app-macbuild/target-server/release/trial serve 48123 21 60" </dev/null >"$dir/gmail.txt" 2>&1 &
  server=$!; n=0
  while ! grep -q ready "$dir/gmail.txt" && [ $n -lt 40 ]; do sleep 0.25; n=$((n + 1)); done
  open -n --stdout "$dir/notes.txt" --stderr "$dir/notes.txt" "$dir/Pulse Mail.app" --args --data "$dir/data2" --keys "$dir/keys.json" --measure "$dir/live.json" --idle 2>>"$dir/open.txt"
  n=0
  while [ ! -f "$dir/live.json" ] && [ $n -lt 130 ]; do
    sleep 1; n=$((n + 1))
    [ $n -lt 8 ] || pgrep -f "$dir/Pulse Mail.app/Contents/MacOS/email" >/dev/null || break
  done
  kill $server
}
main() {
  dir="$HOME/Library/Caches/local.email.trial"
  pkill -f "$dir/Pulse Mail.app/Contents/MacOS/email" 2>/dev/null
  rm -rf "$dir" && mkdir -p "$dir" || return 1
  ssh -T "${MAIL_SERVER:-build-server}" "cat $from" </dev/null | tar -xzf - -C "$dir" || { echo "The test app could not be fetched from the server."; return 1; }
  # For the invented Gmail below, which has no certificate. Only in this copy.
  plutil -insert NSAppTransportSecurity -json '{"NSAllowsLocalNetworking":true}' "$dir/Pulse Mail.app/Contents/Info.plist"
  # Its own identity, so that nothing it does is remembered for the real app.
  plutil -replace CFBundleIdentifier -string local.email.trial "$dir/Pulse Mail.app/Contents/Info.plist"
  codesign --force -s - "$dir/Pulse Mail.app" 2>>"$dir/notes.txt"
  echo "Making 230,000 invented mails (about 400 MB). The Mac can still be used."
  start=$(date +%s)
  "$dir/Pulse Mail.app/Contents/MacOS/email" --sample "$dir/data" 2>"$dir/fill.txt" || { cat "$dir/fill.txt"; return 1; }
  echo "$(($(date +%s) - start)) seconds for 230000 mails" >>"$dir/fill.txt"
  du -sk "$dir/data"/* >>"$dir/fill.txt"
  echo "A mail window opens and moves by itself for about 1 minute."
  echo "Please do not touch the Mac until it says Done here."
  # The start alone, eight times. The first one is after macOS has checked the new app, the others are like any other day.
  for i in 1 2 3 4 5 6 7 8; do
    open -n --stdout "$dir/notes.txt" --stderr "$dir/notes.txt" "$dir/Pulse Mail.app" --args --data "$dir/data" --measure "$dir/start-$i.json" --start-only 2>>"$dir/open.txt"
    n=0
    while [ ! -f "$dir/start-$i.json" ] && [ $n -lt 40 ]; do sleep 0.25; n=$((n + 1)); done
    sleep 1
  done
  open -n --stdout "$dir/notes.txt" --stderr "$dir/notes.txt" "$dir/Pulse Mail.app" --args --data "$dir/data" --measure "$dir/result.json" 2>>"$dir/open.txt"
  n=0
  while [ ! -f "$dir/result.json" ] && [ $n -lt 150 ]; do
    sleep 1; n=$((n + 1))
    [ $n -lt 8 ] || pgrep -f "$dir/Pulse Mail.app/Contents/MacOS/email" >/dev/null || break
  done
  if [ ! -f "$dir/result.json" ]; then
    sleep 4
    crash=$(find "$HOME/Library/Logs/DiagnosticReports" -name 'email-*.ips' -mmin -5 2>/dev/null | tail -1)
    [ -z "$crash" ] || cp "$crash" "$dir/stopped.ips"
  fi
  # What the memory is made of, while the app is still open.
  [ ! -f "$dir/result.json" ] || vmmap -summary "$(pgrep -f "$dir/Pulse Mail.app/Contents/MacOS/email" | head -1)" >"$dir/memory.txt" 2>&1
  [ ! -f "$dir/result.json" ] || live
  sw_vers >"$dir/mac.txt" 2>&1
  COPYFILE_DISABLE=1 tar -czf - -C "$dir" --exclude Pulse Mail.app --exclude data --exclude data2 --exclude WebKit . | ssh -T "${MAIL_SERVER:-build-server}" "cat >$to/incoming && mv $to/incoming $to/result-\$(date +%H%M%S).tgz" || { echo "The results could not be sent."; return 1; }
  if [ -f "$dir/result.json" ]; then
    echo "Done. The Mac is free. You may try the window; close it with Cmd-Q."
  else
    echo "Done, but the test app stopped by itself. Its notes were sent. The Mac is free."
  fi
}
main
