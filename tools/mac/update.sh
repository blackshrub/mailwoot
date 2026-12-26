#!/bin/sh
# Runs on a Mac with a "Developer ID Application" certificate, for about a minute: does a signed Mailwoot put a newer signed one in its own place?
# Once while the window opens, once when the person presses the toast, once when they quit, and once when the window is closed and another app is in
# front. After that a wrongly signed one, which has to be refused.
# MAIL_SERVER is the name in ~/.ssh/config of the machine that builds the app. Both copies are signed here, so this can run before
# tools/mac/release.sh. They carry the name of a trial and use invented mail and an entry of their own in the Keychain, so the real Mailwoot, its mail and
# its sign-in are not touched.
trial=com.mailwoot.trial
version() { plutil -extract CFBundleShortVersionString raw "$1/Contents/Info.plist"; }
# Waits up to $3 seconds for a line in the log.
hear() { n=0; while ! grep -q "$2" "$1" 2>/dev/null; do [ $n -lt $(($3 * 4)) ] || return 1; sleep 0.25; n=$((n + 1)); done; }
sign() { { [ ! -e "$1/Contents/Helpers/apple" ] || codesign --force --options runtime --timestamp=none --sign "$2" "$1/Contents/Helpers/apple"; } && codesign --force --options runtime --timestamp=none --sign "$2" "$1"; }
offer() {
  rm -f "$dir/new.zip"; ditto -c -k --keepParent "$dir/new/Mailwoot.app" "$dir/new.zip"
  printf '{"version":"%s","url":"file://%s","size":%s,"sha256":"%s","macos":"14.0"}\n' "$next" "$dir/new.zip" "$(stat -f %z "$dir/new.zip")" "$(shasum -a 256 "$dir/new.zip" | cut -c1-64)" >"$dir/update.json"
}
# Starts the old version in a folder of its own. $1 is the name of the trial, the rest goes to the app.
begin() {
  name=$1; shift; app="$dir/$name/Mailwoot.app"; log="$dir/results/$name.log"
  mkdir -p "$dir/$name" && cp -Rc "$dir/old/Mailwoot.app" "$app" && cp -Rc "$dir/data" "$dir/$name/data" || return 1
  open -n "$app" --args --data "$dir/$name/data" --keys "$dir/keys" --log "$log" --updates "file://$dir/update.json" "$@"
}
stop() { pkill -f "$dir/$name/Mailwoot.app/Contents/MacOS/email"; sleep 1; }
key() { echo "$1 $2:$("$dir/$1/Mailwoot.app/Contents/MacOS/email" --keychain "$2" 2>&1 | tail -1)" >>"$dir/results/keychain.txt"; }
say() { echo "$1" | tee -a "$dir/results/result.txt"; }
judge() {
  is=$(version "$app"); whole=damaged
  codesign --verify --strict --deep "$app" 2>/dev/null && whole=whole
  if [ "$is" = "$2" ] && [ $whole = whole ]; then say "good: $1, now version $is"; else say "FAILED: $1, version $is and $whole"; bad=1; fi
}
main() {
  server=${MAIL_SERVER:-build-server}; bad=0; dir="$HOME/Library/Caches/$trial/update"
  id=$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)".*/\1/p' | grep -F "${MAC_SIGNER:-}" | sort -u)
  [ "$(printf '%s\n' "$id" | grep -c .)" = 1 ] || { echo "This needs exactly one valid Developer ID Application certificate in the keychain. With several, set MAC_SIGNER to a part of the name of the right one."; return 1; }
  rm -rf "$dir" && mkdir -p "$dir/results" "$dir/old" "$dir/new" || return 1
  ssh -T "$server" "cat /scratch/work/mail_app-out/Mailwoot.tgz" </dev/null | tar -xzf - -C "$dir/old" && [ -x "$dir/old/Mailwoot.app/Contents/MacOS/email" ] || { echo "The app could not be fetched."; return 1; }
  now=$(version "$dir/old/Mailwoot.app"); next="${now%.*}.$((${now##*.} + 1))"
  plutil -replace CFBundleIdentifier -string $trial "$dir/old/Mailwoot.app/Contents/Info.plist"
  # Apple's answer belongs to the app under its real name.
  rm -f "$dir/old/Mailwoot.app/Contents/CodeResources"
  cp -Rc "$dir/old/Mailwoot.app" "$dir/new/"
  plutil -replace CFBundleShortVersionString -string "$next" "$dir/new/Mailwoot.app/Contents/Info.plist"
  { sign "$dir/old/Mailwoot.app" "$id" && sign "$dir/new/Mailwoot.app" "$id"; } >"$dir/results/sign.txt" 2>&1 || { cat "$dir/results/sign.txt"; return 1; }
  "$dir/old/Mailwoot.app/Contents/MacOS/email" --sample "$dir/data" --count 2000 2>"$dir/results/fill.txt" || return 1
  echo '{}' >"$dir/keys"
  offer
  echo "A test window opens and closes by itself a few times. Please leave the Mac alone for a minute."

  # The window opens, and a moment later it is the new version, without a hand. The first number in each line of the log is the time in milliseconds.
  begin opened
  if hear "$log" "update: $now became $next" 30; then
    took=$(awk '/ ready$/ { n++; if (n == 1) from = $1; if (n == 2) { printf "%.1f", ($1 - from) / 1000; exit } }' "$log")
    say "good: the window that opened is the new version after $took s"
  else say "FAILED: the window stays the old version"; bad=1; fi
  # Once is enough. A window that comes and goes for ever would be the worst that can happen here.
  sleep 4; [ "$(grep -c 'starts again' "$log")" = 1 ] || { say "FAILED: it started again $(grep -c 'starts again' "$log") times"; bad=1; }
  if grep -q 'update: in front' "$log"; then say "good: its window is in front"; else say "FAILED: its window is not in front"; bad=1; fi
  # The invented accounts have no sign-in, so Mailwoot asks for one. It does that once, and only in the window that stays.
  [ "$(sed -n '/asks to sign in/p; / became /p' "$log" | sed 's/.* became .*/new/; s/.*asks to.*/asks/' | tr '\n' ,)" = "new,asks," ] || { say "FAILED: the question about the sign-in came at the wrong moment"; bad=1; }
  stop; judge "updated while it opens" "$next"

  # From here on that question hangs on the window, and macOS does not end a program that does not allow it.
  begin pressed --later press
  hear "$log" 'update: offered' 30 && hear "$log" "update: $now became $next" 30 || { say "FAILED: the toast or its button does not work"; bad=1; }
  grep -q 'asks to sign in' "$log" || { say "FAILED: there was no question that could hold it up"; bad=1; }
  stop; judge "updated with the button in the toast" "$next"

  # As Quit in the menu does it. A plain kill would leave the app no time.
  begin quit --later quit
  if hear "$log" 'update: Ready' 30; then
    n=0; while pgrep -f "$app/Contents/MacOS/email" >/dev/null && [ $n -lt 80 ]; do sleep 0.25; n=$((n + 1)); done
    # Still there: what it is busy with tells why.
    [ $n -lt 80 ] || sample "$(pgrep -f "$app/Contents/MacOS/email" | head -1)" 2 -file "$dir/results/quit-hangs.txt" >/dev/null 2>&1
  fi
  stop; judge "updated when the person quits" "$next"
  # What came in its place has to start too.
  log="$dir/results/started.log"; open -n "$app" --args --data "$dir/$name/data" --keys "$dir/keys" --log "$log"
  if hear "$log" ready 20; then say "good: the new version starts"; else say "FAILED: the new version does not start"; bad=1; fi
  stop

  begin closed --later wait --leave 5
  hear "$log" 'update: Ready' 30; open -a Finder
  # Its helpers have the same name and a word of their own behind it, so only the program itself is counted.
  (while :; do pgrep -f "$dir/closed/Mailwoot.app/Contents/MacOS/email (--quiet )?--data" | grep -c .; sleep 0.02; done >"$dir/results/together.txt") & counts=$!
  hear "$log" 'starts again without a window' 30; hear "$log" 'runs without a window' 30; sleep 3; stop
  judge "updated while the window was closed" "$next"
  # With two of them at once the Dock makes a second icon, and the one that the person keeps there loses the number of unread mail.
  kill "$counts" 2>/dev/null; most=$(sort -n "$dir/results/together.txt" | tail -1)
  if [ "$most" = 1 ] && grep -q '^0' "$dir/results/together.txt"; then say "good: the new one starts when the old one is gone"
  else say "FAILED: $most programs ran at once"; bad=1; fi
  # The agent of macOS for the menu bar knows a process by its number, and refuses the icon of one that started again under the same number.
  refused=$(log show --last 1m --style compact --predicate "process == \"MenuBarAgent\" AND eventMessage CONTAINS \"$trial\" AND eventMessage CONTAINS \"does not match provided vpid\"" 2>/dev/null | grep -c vpid)
  if [ "$refused" = 0 ] && [ "$(awk '/ (starts again|runs) without a window$/ { print $2 }' "$log" | sort -u | grep -c .)" = 2 ]; then say "good: the icon in the menu bar stays after the window was closed"
  else say "FAILED: the icon in the menu bar is gone after the window was closed ($refused times refused)"; bad=1; fi

  # Up to 0.1.10 the version before starts this one under its own number. This one takes a new number then.
  log="$dir/results/number.log"; sh -c 'sleep 7; exec "$@"' sh "$app/Contents/MacOS/email" --quiet --data "$dir/$name/data" --keys "$dir/keys" --log "$log" &
  hear "$log" 'runs without a window' 30; stop
  if [ "$(awk '/ leaves its old number$/ { old = $2 } / runs without a window$/ { new = $2; n++ } END { print (old && n == 1 && new != old) }' "$log")" = 1 ]; then say "good: a program that got an old number takes a new one"
  else say "FAILED: a program that got an old number keeps it"; bad=1; fi

  # The Keychain goes by the signature too. A new version must read what the one before has kept, and an entry of a build with another signature,
  # which brings up a question, must be free of it once it was made anew. Nothing here asks: where macOS would, the app says so.
  mkdir "$dir/other" && cp -Rc "$dir/old/Mailwoot.app" "$dir/other/" && sign "$dir/other/Mailwoot.app" - >>"$dir/results/sign.txt" 2>&1
  key old make; key new read; key new change; key old read; key other make; key old read; key old make; key new read; key new forget
  asked=$(cut -d: -f2 "$dir/results/keychain.txt" | tr '\n' ,)
  if [ "$asked" = "done,done,done,done,done,macOS asks,done,done,done," ]; then say "good: a new version uses the sign-in in the Keychain without a question"
  else say "FAILED: the Keychain: $asked"; bad=1; fi

  sign "$dir/new/Mailwoot.app" - >>"$dir/results/sign.txt" 2>&1; offer
  begin refused
  hear "$log" 'update: Failed' 30 || { say "FAILED: it said nothing about the wrong signature"; bad=1; }
  stop; judge "another signature is refused" "$now"

  COPYFILE_DISABLE=1 tar -czf - -C "$dir" results | ssh -T "$server" "cat >/scratch/work/mail_app-results/update-$(date -u +%H%M%S).tgz"
  rm -rf "$dir"
  [ $bad = 0 ] && echo "Done: the update works." || { echo "Done: the update does NOT work yet. The reason is at the server."; return 1; }
}
main
