#!/bin/sh
# MAIL_SERVER is the name in ~/.ssh/config of the machine that builds the app.
# Runs on the test Mac for about three minutes: the app presses its own controls with three invented accounts and takes pictures of its own
# windows. No real mail and no other app is touched. `tour.sh album` takes the pictures for the README and mailwoot.com instead, with other mail. After that Apple's own tool makes the layered icon, if Xcode is there.
main() {
  server=${MAIL_SERVER:-build-server}; kit=/scratch/work/mail_app-macbuild; out=${MAIL_OUT:-/scratch/work/mail_app-out}; kind=${1:-tour}
  dir="$HOME/Library/Caches/com.mailwoot.trial/tour"; app="$dir/Mailwoot.app"; at=http://127.0.0.1:48123
  rm -rf "$dir" && mkdir -p "$dir/data" "$dir/results/icon" || return 1
  ssh -T "$server" "cat $out/Mailwoot.tgz" </dev/null | tar -xzf - -C "$dir" || { echo "The test app could not be fetched from the server."; return 1; }
  # The invented Gmail has no certificate, and this copy gets an identity of its own.
  plutil -insert NSAppTransportSecurity -json '{"NSAllowsLocalNetworking":true}' "$app/Contents/Info.plist"
  plutil -replace CFBundleIdentifier -string com.mailwoot.trial "$app/Contents/Info.plist"
  # The program for the model of macOS answers four invented mails, in English, German, Indonesian and French. For a language that it does not know it says so.
  mkdir "$app/Contents/Helpers"; ssh -T "$server" "cat $out/apple.swift" </dev/null >"$dir/apple.swift"
  if xcrun swiftc -O -target arm64-apple-macos26.0 "$dir/apple.swift" -o "$app/Contents/Helpers/apple" >"$dir/results/apple.txt" 2>&1 && [ "$kind" = tour ]; then
    echo '[{"what":"English","me":"Laura Chen","from":"Mark","mail":"Hi Laura, could we move our call on Thursday to 3 pm? Also, did you look at the draft contract? Thanks, Mark","notes":"3pm ok. section 4 needs the new address, rest is fine"},
      {"what":"German","me":"Laura Chen","from":"Jonas","mail":"Hallo Laura, kannst du mir bitte bis Freitag die Fotos vom Messestand schicken? Und wie viele Prospekte haben wir noch?","notes":"fotos morgen. prospekte ca 200"},
      {"what":"Indonesian","me":"Bima Prakoso","from":"Sari","mail":"Mas Bima, pelatihan besok jam berapa dan di mana ya? Perlu bawa apa? Makasih, Sari","notes":"jam 8, aula lantai 2, bawa laptop"},
      {"what":"French thanks","me":"Laura Chen","from":"Claire","mail":"Merci beaucoup pour ton aide hier !","notes":""}]' >"$dir/mails.json"
    "$app/Contents/MacOS/email" --draft-race "$dir/mails.json" >>"$dir/results/apple.txt" 2>&1
  fi
  codesign --force --deep -s - "$app" 2>/dev/null
  echo "{\"installed\":{\"client_id\":\"trial\",\"client_secret\":\"trial\",\"auth_uri\":\"$at/auth\",\"token_uri\":\"$at/token\",\"api_uri\":\"$at\"}}" >"$dir/data/google.json"
  # Known to Microsoft under an invented name, so that its button is there.
  echo '{"client_id":"trial"}' >"$dir/data/microsoft.json"
  echo '{"user0@mail.example":"key-0","user1@mail.example":"key-1","user2@mail.example":"key-2"}' >"$dir/keys.json"
  serve="3 60 shown"; album=
  if [ "$kind" = album ]; then
    serve="3 0 album"; album="--album ${MAIL_ALBUM:-yes}"
    echo '{"ana@studionorte.example":"key-0","ana.reyes@mail.example":"key-1","orders@studionorte.example":"key-2"}' >"$dir/keys.json"
  fi
  # A round that was stopped in the middle leaves its invented Gmail behind, and that one would answer this round until it ends.
  pkill -f "48123:127.0.0.1:48123"
  ssh -T "$server" "pkill -f 'trial serve 4812[3]'" </dev/null
  ssh -T -o ExitOnForwardFailure=yes -L 48123:127.0.0.1:48123 "$server" "timeout 420 $kit/target-server/release/trial serve 48123 $serve" </dev/null >"$dir/gmail.txt" 2>&1 &
  gmail=$!; n=0
  while ! grep -q ready "$dir/gmail.txt" && [ $n -lt 40 ]; do sleep 0.25; n=$((n + 1)); done
  echo "The mail window now works by itself for about three minutes. Please leave the Mac alone until it says Done."
  grep -q ready "$dir/gmail.txt" || { echo "The invented Gmail did not start: $(tail -1 "$dir/gmail.txt")"; kill $gmail 2>/dev/null; return 1; }
  start=$(date +%s)
  defaults delete com.mailwoot.trial 2>/dev/null
  open -n --stdout "$dir/results/notes.txt" --stderr "$dir/results/notes.txt" "$app" --args --data "$dir/data" --keys "$dir/keys.json" --tour "$dir/results" $album
  sleep 5; n=0
  while pgrep -f "$app/Contents/MacOS/email" >/dev/null && [ $n -lt 360 ]; do sleep 1; n=$((n + 1)); done
  pkill -f "$app/Contents/MacOS/email"; kill $gmail
  cp "$dir/gmail.txt" "$dir/results/gmail.txt"
  crash=$(find "$HOME/Library/Logs/DiagnosticReports" -name 'email-*.ips' -mmin -4 2>/dev/null | tail -1)
  [ -z "$crash" ] || cp "$crash" "$dir/results/stopped.ips"
  if [ "$kind" = tour ] && xcrun --find actool >/dev/null 2>&1; then
    ssh -T "$server" "tar -C /scratch/work/mail_app-out -czf - Mailwoot.icon" </dev/null | tar -xzf - -C "$dir"
    xcrun actool "$dir/Mailwoot.icon" --compile "$dir/results/icon" --app-icon Mailwoot --platform macosx --minimum-deployment-target 14.0 \
      --output-partial-info-plist "$dir/results/icon/part.plist" >"$dir/results/icon/notes.txt" 2>&1
  fi
  sw_vers >"$dir/results/mac.txt" 2>&1
  COPYFILE_DISABLE=1 tar -czf - -C "$dir" results | ssh -T "$server" "cat >/scratch/work/mail_app-results/incoming && mv /scratch/work/mail_app-results/incoming /scratch/work/mail_app-results/$kind-\$(date +%H%M%S).tgz" || { echo "The results could not be sent."; return 1; }
  rm -rf "$dir"
  echo "Done with the tour in $(($(date +%s) - start)) seconds."
}
main "$@"
