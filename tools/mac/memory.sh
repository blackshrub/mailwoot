#!/bin/sh
# MAIL_SERVER is the name in ~/.ssh/config of the machine that builds the app.
# Runs on the test Mac for about 2 minutes: how long a start takes, what the app takes after the start, after 60 mails, out of sight and
# without a window, what happens when it starts itself again without one, and how fast it opens mail and scrolls.
# With SHORT=1 only the pictures, the memory with a window, the start without one and the speed, in about two minutes.
# Invented mail only, in a cache folder of its own. No other app is touched, except that the Finder comes to the front once.
email() { "$dir/Mailwoot.app/Contents/MacOS/email" "$@"; }
until_there() { n=0; while [ ! -f "$1" ] && [ $n -lt $(($2 * 4)) ]; do sleep 0.25; n=$((n + 1)); done; }
look() {
  footprint "$1" >"$dir/results/$2.txt" 2>&1
  vmmap "$1" 2>&1 | grep -E 'IOSurface|IOAccelerator|CoreAnimation|MALLOC|MallocZone|FRAG' >"$dir/results/$2-surfaces.txt"
}
# One look at the memory. The app ends by itself. The pass "stacks" also writes down which code asked for the memory, and is not a figure.
pass() {
  name=$1; data=$2; shift 2
  [ $name != stacks ] || export MallocStackLogging=lite
  "$dir/Mailwoot.app/Contents/MacOS/email" --data "$data" --memory "$dir/results/$name.json" --log "$dir/results/$name.log" "$@" 2>"$dir/results/$name.txt" &
  app=$!
  unset MallocStackLogging
  until_there "$dir/results/$name.json.ready" 40; look $app "$name-open"
  [ $name != memory ] || heap -s $app 2>&1 | head -60 >"$dir/results/heap.txt"
  [ $name != stacks ] || malloc_history $app -allBySize 2>&1 | head -400 | cut -c1-2500 >"$dir/results/stacks.txt"
  until_there "$dir/results/$name.json.hidden" 40; look $app "$name-hidden"
  until_there "$dir/results/$name.json" 20
  kill $app 2>/dev/null
}
# The window is closed, the Finder comes to the front, and the program starts itself again. Does macOS keep it as the same app all the time?
again() {
  log="$dir/results/again.log"
  open -n "$dir/Mailwoot.app" --args --data "$dir/data" --log "$log" --leave 2
  until_there "$log" 10; sleep 3
  while [ ! -f "$dir/seen" ]; do echo "$(perl -MTime::HiRes=time -e 'printf "%d", time*1000') $(lsappinfo find bundleid=com.mailwoot.trial | tr '\n' ' ')"; done >"$dir/results/again-apps.txt" &
  open -a Finder
  n=0; while ! grep -q "runs without a window" "$log" && [ $n -lt 40 ]; do sleep 0.25; n=$((n + 1)); done
  sleep 3; touch "$dir/seen"
  app=$(pgrep -f "$dir/Mailwoot.app/Contents/MacOS/email" | head -1)
  lsappinfo info -app com.mailwoot.trial >"$dir/results/again-info.txt" 2>&1
  look "$app" again-quiet
  open "$dir/Mailwoot.app"; sleep 3
  look "$app" again-back
  kill "$app" 2>/dev/null
}
main() {
  dir="$HOME/Library/Caches/com.mailwoot.trial/memory"
  rm -rf "$dir" && mkdir -p "$dir/results/shots" || return 1
  ssh -T "${MAIL_SERVER:-build-server}" "cat /scratch/work/mail_app-out/Mailwoot.tgz" </dev/null | tar -xzf - -C "$dir" || { echo "The test app could not be fetched from the server."; return 1; }
  plutil -replace CFBundleIdentifier -string com.mailwoot.trial "$dir/Mailwoot.app/Contents/Info.plist"
  codesign --force -s - "$dir/Mailwoot.app" 2>/dev/null
  echo "Filling in invented mail. Then a test window opens, moves and closes by itself. About 2 minutes. Please leave the Mac alone until it says Done."
  start=$(date +%s)
  email --sample "$dir/data" --count 60000 2>"$dir/results/fill.txt" || return 1
  cp -Rc "$dir/data" "$dir/data2"
  echo "$(($(date +%s) - start)) seconds for 60000 mails" >>"$dir/results/fill.txt"
  [ -n "$SHORT" ] || for i in 1 2 3 4 5 6; do
    open -n "$dir/Mailwoot.app" --args --data "$dir/data" --measure "$dir/results/start-$i.json" --start-only
    until_there "$dir/results/start-$i.json" 10; sleep 0.5
  done
  open -n "$dir/Mailwoot.app" --args --data "$dir/data" --shots "$dir/results/shots"
  until_there "$dir/results/shots/account.png" 17; sleep 0.5
  [ "$(cat "$dir/results/shots/account.txt" 2>/dev/null)" = whole ] || echo "FAILED: an account that is opened for the first time does not show all of its folders at once."
  if [ -z "$SHORT" ]; then
    # The one without a window takes no notice of the other, so both run at once.
    pass quiet "$dir/data2" --quiet &
  fi
  pass memory "$dir/data" --unseen 3 --again "$dir/results/seen-again.png"
  wait
  again
  # Nothing else runs while the speed is measured.
  for i in 1 2 3 4 5 6; do
    open -n "$dir/Mailwoot.app" --args --data "$dir/data" --measure "$dir/results/begin-$i.json" --start-only
    until_there "$dir/results/begin-$i.json" 8; sleep 0.2
  done
  open -n "$dir/Mailwoot.app" --args --data "$dir/data" --measure "$dir/results/speed.json" --short
  until_there "$dir/results/speed.json" 60
  # The same without the early call to the threads that draw.
  open -n "$dir/Mailwoot.app" --args --data "$dir/data" --measure "$dir/results/speed-asleep.json" --short --asleep
  until_there "$dir/results/speed-asleep.json" 60
  pkill -f "$dir/Mailwoot.app/Contents/MacOS/email"
  # For the next round of work, not a figure: which code the time of a start and the memory go to.
  if [ -z "$SHORT" ]; then
    # The program itself and not `email`, or the number would be that of the shell. It waits until the profiler looks at it.
    "$dir/Mailwoot.app/Contents/MacOS/email" --data "$dir/data" --measure "$dir/results/sampled.json" --start-only --hold 2000 2>/dev/null &
    sample $! 3 1 -mayDie -file "$dir/results/sampled.txt" >/dev/null 2>&1
    until_there "$dir/results/sampled.json" 8
    "$dir/Mailwoot.app/Contents/MacOS/email" --data "$dir/data" --measure "$dir/results/sampled-speed.json" --short 2>/dev/null &
    sleep 2; sample $! 40 1 -mayDie -file "$dir/results/sampled-speed.txt" >/dev/null 2>&1
    until_there "$dir/results/sampled-speed.json" 20
    pass stacks "$dir/data" --unseen 3
    pkill -f "$dir/Mailwoot.app/Contents/MacOS/email"
  fi
  # A trial has invented mail and must never bring up a question about the sign-in of the person.
  log show --last 5m --predicate 'process == "securityd" AND eventMessage CONTAINS "displaying keychain prompt"' 2>/dev/null | grep -c 'com.mailwoot' >"$dir/results/asked.txt"
  [ "$(cat "$dir/results/asked.txt")" = 0 ] || echo "FAILED: macOS asked about the Keychain $(cat "$dir/results/asked.txt") times."
  crash=$(find "$HOME/Library/Logs/DiagnosticReports" -name 'email-*.ips' -mmin -5 2>/dev/null | tail -1)
  [ -z "$crash" ] || cp "$crash" "$dir/results/stopped.ips"
  COPYFILE_DISABLE=1 tar -czf - -C "$dir" results | ssh -T "${MAIL_SERVER:-build-server}" "cat >/scratch/work/mail_app-results/incoming && mv /scratch/work/mail_app-results/incoming /scratch/work/mail_app-results/memory-\$(date +%H%M%S).tgz" || { echo "The results could not be sent."; return 1; }
  rm -rf "$dir"
  echo "Done in $(($(date +%s) - start)) seconds."
}
main
