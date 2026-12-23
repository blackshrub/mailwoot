#!/bin/sh
# MAIL_SERVER is the name in ~/.ssh/config of the machine that builds the app. MAIL_ACCOUNT is the one Gmail account that the demo may use.
# Runs on the test Mac for about four minutes and records the video that Google asks for before it approves the app: signing in, reading,
# writing and organizing. The app does all of it by itself with one mail that it writes to its own account. A person only signs in and presses
# the buttons on Google's pages. A plain ground covers everything else on the screen.
main() {
  server=${MAIL_SERVER:-build-server}; account=${MAIL_ACCOUNT:-}
  dir="$HOME/Library/Caches/com.mailwoot.trial/demo"; app="$dir/Mailwoot.app"; web="$dir/browser"; video="$dir/results/screen.mov"
  [ -n "$account" ] || { echo "Say with MAIL_ACCOUNT which Gmail account the demo may use."; return 1; }
  [ -d "/Applications/Google Chrome.app" ] || { echo "The demo needs Google Chrome in the Applications folder."; return 1; }
  key=
  for file in $(ls -t "$HOME/Downloads" | grep '^client_secret_.*\.json$' | tr ' ' '?'); do
    for one in "$HOME/Downloads"/$file; do [ -n "$key" ] || ! grep -q '"installed"' "$one" || key=$one; done
  done
  [ -n "$key" ] || key="$HOME/Library/Application Support/com.mailwoot.app/google.json"
  if ! grep -q '"installed"' "$key" 2>/dev/null; then
    echo "There is no Google file yet. In Google Cloud, under Clients, make one of the type Desktop app, download its JSON file, then run this command again."; return 1
  fi
  if [ "$(osascript -l JavaScript -e 'ObjC.bindFunction("CGRequestScreenCaptureAccess", ["bool", []]); $.CGRequestScreenCaptureAccess()' 2>/dev/null)" = false ]; then
    open "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
    echo "macOS has to allow the recording first. In the window that opened, turn on this terminal app, quit it, open it again and run the same command."; return 1
  fi
  pkill -f "$app/Contents/MacOS/email"; pkill -f "user-data-dir=$web"
  rm -rf "$dir" && mkdir -p "$dir/data" "$dir/results" && chmod 700 "$dir" || return 1
  ssh -T "$server" "cat /scratch/work/mail_app-out/Mailwoot.tgz" </dev/null | tar -xzf - -C "$dir" || { echo "The app could not be fetched from the server."; return 1; }
  # This copy gets an identity of its own, and keeps its key to the account in memory only.
  plutil -replace CFBundleIdentifier -string com.mailwoot.trial "$app/Contents/Info.plist"
  codesign --force -s - "$app" 2>/dev/null
  cp "$key" "$dir/data/google.json"; echo '{}' >"$dir/keys.json"
  record "$dir/try.mov"; sleep 2; finish
  [ -s "$dir/try.mov" ] || { echo "The screen could not be recorded. Please send what is written above."; return 1; }
  area=$(osascript -l JavaScript -e 'ObjC.import("AppKit"); const s = $.NSScreen.screens.objectAtIndex(0), f = s.frame.size, v = s.visibleFrame;
    const w = Math.min(1360, v.size.width - 40), h = Math.min(850, v.size.height - 20);
    [(f.width - w) / 2, f.height - v.origin.y - v.size.height + (v.size.height - h) / 2, w, h].map(Math.round).join(",")')
  place=$(echo "$area" | cut -d, -f1,2); size=$(echo "$area" | cut -d, -f3,4)
  open -na "Google Chrome" --args --user-data-dir="$web" --no-first-run --no-default-browser-check --window-position="$place" --window-size="$size" \
    "https://accounts.google.com/ServiceLogin?service=mail&hl=en&continue=https%3A%2F%2Fmail.google.com%2Fmail%2F%3Fhl%3Den"
  echo
  echo "Google project: $(sed -n 's/.*"project_id":"\([^"]*\)".*/\1/p' "$key")"
  echo "1. A clean Chrome window has opened. Sign in there with $account. This part is not recorded."
  echo "2. Turn on Do Not Disturb, so that no notification comes into the video."
  echo "3. Press Return here. The recording starts, and Google's page comes by itself."
  echo "   On that page: choose the account, Advanced, Go to Mailwoot (unsafe), then Continue. Tick the Gmail permission if it has a box."
  echo "   After that, leave the Mac alone until it says Done."
  read -r _ </dev/tty || return 1
  date +%s >"$dir/results/began.txt"; echo "$area" >"$dir/results/area.txt"
  record "$video"; sleep 1
  open -n --stdout "$dir/results/notes.txt" --stderr "$dir/results/notes.txt" "$app" --args --data "$dir/data" --keys "$dir/keys.json" --browser "$web" \
    --area "$area" --only "$account" --demo "$dir/results"
  sleep 5; n=0
  while pgrep -f "$app/Contents/MacOS/email" >/dev/null && [ $n -lt 720 ]; do sleep 1; n=$((n + 1)); done
  pkill -f "$app/Contents/MacOS/email"
  finish
  pkill -f "user-data-dir=$web"
  crash=$(find "$HOME/Library/Logs/DiagnosticReports" -name 'email-*.ips' -mmin -14 2>/dev/null | tail -1)
  [ -z "$crash" ] || cp "$crash" "$dir/results/stopped.ips"
  sw_vers >"$dir/results/mac.txt" 2>&1
  echo "Sending the recording to the server..."
  name=demo-$(date +%H%M%S).tgz
  if COPYFILE_DISABLE=1 tar -czf - -C "$dir" results | ssh -T "$server" "umask 077; cat >/scratch/work/mail_app-results/incoming && mv /scratch/work/mail_app-results/incoming /scratch/work/mail_app-results/$name"; then
    sleep 1; rm -rf "$dir"; echo "Done. The recording is on the server as $name, and nothing of the demo is left on this Mac."
  else
    rm -rf "$web" "$dir/data"; echo "The recording could not be sent. It is still at $video"; return 1
  fi
}
# The recorder stops at a letter on its input, so it gets one that stays open. With `set -m` it also hears an interrupt.
record() {
  rm -f "$dir/stop"; mkfifo "$dir/stop"
  set -m; screencapture -v -x -D1 "$1" <"$dir/stop" & recorder=$!; set +m
  exec 3>"$dir/stop"
}
finish() {
  echo >&3; exec 3>&-; n=0
  while kill -0 "$recorder" 2>/dev/null && [ $n -lt 60 ]; do
    [ $n -ne 16 ] || kill -INT "$recorder"
    sleep 0.5; n=$((n + 1))
  done
}
main
