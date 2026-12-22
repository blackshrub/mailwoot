#!/bin/sh
# MAIL_SERVER is the name in ~/.ssh/config of the machine that builds the app.
# Runs on the test Mac for about a minute and a half: the app presses its own controls with three invented accounts and takes pictures of its own
# windows. No real mail and no other app is touched. After that Apple's own tool makes the layered icon, if Xcode is there.
main() {
  server=${MAIL_SERVER:-build-server}; kit=/scratch/work/mail_app-macbuild
  dir="$HOME/Library/Caches/local.email.trial/tour"; app="$dir/Pulse Mail.app"; at=http://127.0.0.1:48123
  rm -rf "$dir" && mkdir -p "$dir/data" "$dir/results/icon" || return 1
  ssh -T "$server" "cat /scratch/work/mail_app-out/PulseMail.tgz" </dev/null | tar -xzf - -C "$dir" || { echo "The test app could not be fetched from the server."; return 1; }
  # The invented Gmail has no certificate, and this copy gets an identity of its own.
  plutil -insert NSAppTransportSecurity -json '{"NSAllowsLocalNetworking":true}' "$app/Contents/Info.plist"
  plutil -replace CFBundleIdentifier -string local.email.trial "$app/Contents/Info.plist"
  codesign --force -s - "$app" 2>/dev/null
  echo "{\"installed\":{\"client_id\":\"trial\",\"client_secret\":\"trial\",\"auth_uri\":\"$at/auth\",\"token_uri\":\"$at/token\",\"api_uri\":\"$at\"}}" >"$dir/data/google.json"
  echo '{"user0@mail.example":"key-0","user1@mail.example":"key-1","user2@mail.example":"key-2"}' >"$dir/keys.json"
  ssh -T -o ExitOnForwardFailure=yes -L 48123:127.0.0.1:48123 "$server" "timeout 200 $kit/target-server/release/trial serve 48123 3 60 shown" </dev/null >"$dir/gmail.txt" 2>&1 &
  gmail=$!; n=0
  while ! grep -q ready "$dir/gmail.txt" && [ $n -lt 40 ]; do sleep 0.25; n=$((n + 1)); done
  echo "The mail window now works by itself for about 90 seconds. Please leave the Mac alone until it says Done."
  start=$(date +%s)
  defaults delete local.email.trial 2>/dev/null
  open -n --stdout "$dir/results/notes.txt" --stderr "$dir/results/notes.txt" "$app" --args --data "$dir/data" --keys "$dir/keys.json" --tour "$dir/results"
  sleep 5; n=0
  while pgrep -f "$app/Contents/MacOS/email" >/dev/null && [ $n -lt 150 ]; do sleep 1; n=$((n + 1)); done
  pkill -f "$app/Contents/MacOS/email"; kill $gmail
  crash=$(find "$HOME/Library/Logs/DiagnosticReports" -name 'email-*.ips' -mmin -4 2>/dev/null | tail -1)
  [ -z "$crash" ] || cp "$crash" "$dir/results/stopped.ips"
  if xcrun --find actool >/dev/null 2>&1; then
    ssh -T "$server" "tar -C /scratch/work/mail_app-out -czf - PulseMail.icon" </dev/null | tar -xzf - -C "$dir"
    xcrun actool "$dir/PulseMail.icon" --compile "$dir/results/icon" --app-icon PulseMail --platform macosx --minimum-deployment-target 14.0 \
      --output-partial-info-plist "$dir/results/icon/part.plist" >"$dir/results/icon/notes.txt" 2>&1
  fi
  sw_vers >"$dir/results/mac.txt" 2>&1
  COPYFILE_DISABLE=1 tar -czf - -C "$dir" results | ssh -T "$server" "cat >/scratch/work/mail_app-results/incoming && mv /scratch/work/mail_app-results/incoming /scratch/work/mail_app-results/tour-\$(date +%H%M%S).tgz" || { echo "The results could not be sent."; return 1; }
  rm -rf "$dir"
  echo "Done with the tour in $(($(date +%s) - start)) seconds."
}
main
