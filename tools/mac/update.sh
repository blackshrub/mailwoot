#!/bin/sh
# Runs on a Mac with a "Developer ID Application" certificate, for about a minute: does a signed Mailwoot put a newer signed one in its own place?
# Once when the person quits, and once when the window is closed and another app is in front. After that a wrongly signed one, which has to be refused.
# MAIL_SERVER is the name in ~/.ssh/config of the machine that has the signed app. Both apps carry the name of a trial and use invented mail, so the
# real Mailwoot, its mail and its Keychain are not touched.
trial=com.mailwoot.trial
version() { plutil -extract CFBundleShortVersionString raw "$1/Contents/Info.plist"; }
# Waits up to $3 seconds for a line in the log.
hear() { n=0; while ! grep -q "$2" "$1" 2>/dev/null; do [ $n -lt $(($3 * 4)) ] || return 1; sleep 0.25; n=$((n + 1)); done; }
sign() { codesign --force --options runtime --timestamp=none --sign "$2" "$1/Contents/Helpers/apple" && codesign --force --options runtime --timestamp=none --sign "$2" "$1"; }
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
  ssh -T "$server" "cat /scratch/work/mail_app-out/Mailwoot.zip" </dev/null >"$dir/signed.zip" && ditto -x -k "$dir/signed.zip" "$dir/old" || { echo "The signed app could not be fetched."; return 1; }
  now=$(version "$dir/old/Mailwoot.app"); next="${now%.*}.$((${now##*.} + 1))"
  plutil -replace CFBundleIdentifier -string $trial "$dir/old/Mailwoot.app/Contents/Info.plist"
  # Apple's answer belongs to the app under its real name.
  rm -f "$dir/old/Mailwoot.app/Contents/CodeResources"
  cp -Rc "$dir/old/Mailwoot.app" "$dir/new/"
  plutil -replace CFBundleShortVersionString -string "$next" "$dir/new/Mailwoot.app/Contents/Info.plist"
  { sign "$dir/old/Mailwoot.app" "$id" && sign "$dir/new/Mailwoot.app" "$id"; } >"$dir/results/sign.txt" 2>&1 || { cat "$dir/results/sign.txt"; return 1; }
  "$dir/old/Mailwoot.app/Contents/MacOS/email" --sample "$dir/data" --count 2000 2>"$dir/results/fill.txt" || return 1
  offer
  echo "A test window opens and closes by itself a few times. Please leave the Mac alone for a minute."

  begin quit
  if hear "$log" 'update: Ready' 30; then
    # As Quit in the menu does it. A plain kill would leave the app no time.
    osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSRunningApplication.runningApplicationsWithBundleIdentifier('$trial').js.forEach(app => app.terminate)" >>"$dir/results/sign.txt" 2>&1
    n=0; while pgrep -f "$app/Contents/MacOS/email" >/dev/null && [ $n -lt 40 ]; do sleep 0.25; n=$((n + 1)); done
  fi
  stop; judge "updated when the person quits" "$next"
  # What came in its place has to start too.
  rm -f "$log"; open -n "$app" --args --data "$dir/$name/data" --keys "$dir/keys" --log "$log"
  if hear "$log" ready 20; then say "good: the new version starts"; else say "FAILED: the new version does not start"; bad=1; fi
  stop

  begin closed --leave 5
  hear "$log" 'update: Ready' 30; open -a Finder
  hear "$log" 'starts again without a window' 30; stop
  judge "updated while the window was closed" "$next"

  sign "$dir/new/Mailwoot.app" - >>"$dir/results/sign.txt" 2>&1; offer
  begin refused
  hear "$log" 'update: Failed' 30 || { say "FAILED: it said nothing about the wrong signature"; bad=1; }
  stop; judge "another signature is refused" "$now"

  COPYFILE_DISABLE=1 tar -czf - -C "$dir" results | ssh -T "$server" "cat >/scratch/work/mail_app-results/update-$(date -u +%H%M%S).tgz"
  rm -rf "$dir"
  [ $bad = 0 ] && echo "Done: the update works." || { echo "Done: the update does NOT work yet. The reason is at the server."; return 1; }
}
main
