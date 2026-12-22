#!/bin/sh
# Runs on the test Mac: fetches the trial app, lets it fill a folder with invented mail, measure itself for about four minutes, and sends the figures back.
# It works only in its own cache folder. No mail account, no setting and no other app is touched.
from=${MAIL_FROM:-/scratch/work/mail_app-out/PulseMail.tgz}
to=/scratch/work/mail_app-hasil
# 21 invented accounts on an invented Gmail that runs on the server for as long as this takes. The app reaches it with its real network code.
live() {
  echo "Sekarang 21 akun tiruan selama sekitar 90 detik. Kalau macOS bertanya soal notifikasi, pilih Allow: email tiruan masuk tiap 10 detik."
  pkill -f "$dir/Pulse Mail.app/Contents/MacOS/email"; sleep 1
  at=http://127.0.0.1:48123; mkdir -p "$dir/data2"
  echo "{\"installed\":{\"client_id\":\"uji\",\"client_secret\":\"uji\",\"auth_uri\":\"$at/auth\",\"token_uri\":\"$at/token\",\"api_uri\":\"$at\"}}" >"$dir/data2/google.json"
  keys=; for n in $(seq 0 20); do keys="$keys,\"akun$n@contoh.example\":\"kunci-$n\""; done
  echo "{${keys#,}}" >"$dir/kunci.json"
  ssh -T -o ExitOnForwardFailure=yes -L 48123:127.0.0.1:48123 build-server "timeout 180 /scratch/work/mail_app-macbuild/target-server/release/trial serve 48123 21 60" </dev/null >"$dir/gmail.txt" 2>&1 &
  server=$!; n=0
  while ! grep -q ready "$dir/gmail.txt" && [ $n -lt 40 ]; do sleep 0.25; n=$((n + 1)); done
  open -n --stdout "$dir/catatan.txt" --stderr "$dir/catatan.txt" "$dir/Pulse Mail.app" --args --data "$dir/data2" --kunci "$dir/kunci.json" --uji "$dir/hidup.json" --diam 2>>"$dir/buka.txt"
  n=0
  while [ ! -f "$dir/hidup.json" ] && [ $n -lt 130 ]; do
    sleep 1; n=$((n + 1))
    [ $n -lt 8 ] || pgrep -f "$dir/Pulse Mail.app/Contents/MacOS/email" >/dev/null || break
  done
  kill $server
}
main() {
  dir="$HOME/Library/Caches/local.email.trial"
  pkill -f "$dir/Pulse Mail.app/Contents/MacOS/email" 2>/dev/null
  rm -rf "$dir" && mkdir -p "$dir" || return 1
  ssh -T build-server "cat $from" </dev/null | tar -xzf - -C "$dir" || { echo "Gagal mengambil app uji dari server."; return 1; }
  # For the invented Gmail below, which has no certificate. Only in this copy.
  plutil -insert NSAppTransportSecurity -json '{"NSAllowsLocalNetworking":true}' "$dir/Pulse Mail.app/Contents/Info.plist"
  # Its own identity, so that nothing it does is remembered for the real app.
  plutil -replace CFBundleIdentifier -string local.email.trial "$dir/Pulse Mail.app/Contents/Info.plist"
  codesign --force -s - "$dir/Pulse Mail.app" 2>>"$dir/catatan.txt"
  echo "Menyiapkan 230.000 email karangan (sekitar 400 MB). Mac masih boleh dipakai."
  start=$(date +%s)
  "$dir/Pulse Mail.app/Contents/MacOS/email" --contoh "$dir/data" 2>"$dir/isi.txt" || { cat "$dir/isi.txt"; return 1; }
  echo "$(($(date +%s) - start)) detik untuk 230000 email" >>"$dir/isi.txt"
  du -sk "$dir/data"/* >>"$dir/isi.txt"
  echo "Jendela email akan terbuka dan bergerak sendiri sekitar 1 menit."
  echo "Mohon jangan sentuh Mac sampai muncul tulisan Selesai di sini."
  # The start alone, eight times. The first one is after macOS has checked the new app, the others are like any other day.
  for i in 1 2 3 4 5 6 7 8; do
    open -n --stdout "$dir/catatan.txt" --stderr "$dir/catatan.txt" "$dir/Pulse Mail.app" --args --data "$dir/data" --uji "$dir/mulai-$i.json" --mulai 2>>"$dir/buka.txt"
    n=0
    while [ ! -f "$dir/mulai-$i.json" ] && [ $n -lt 40 ]; do sleep 0.25; n=$((n + 1)); done
    sleep 1
  done
  open -n --stdout "$dir/catatan.txt" --stderr "$dir/catatan.txt" "$dir/Pulse Mail.app" --args --data "$dir/data" --uji "$dir/hasil.json" 2>>"$dir/buka.txt"
  n=0
  while [ ! -f "$dir/hasil.json" ] && [ $n -lt 150 ]; do
    sleep 1; n=$((n + 1))
    [ $n -lt 8 ] || pgrep -f "$dir/Pulse Mail.app/Contents/MacOS/email" >/dev/null || break
  done
  if [ ! -f "$dir/hasil.json" ]; then
    sleep 4
    crash=$(find "$HOME/Library/Logs/DiagnosticReports" -name 'email-*.ips' -mmin -5 2>/dev/null | tail -1)
    [ -z "$crash" ] || cp "$crash" "$dir/berhenti.ips"
  fi
  # What the memory is made of, while the app is still open.
  [ ! -f "$dir/hasil.json" ] || vmmap -summary "$(pgrep -f "$dir/Pulse Mail.app/Contents/MacOS/email" | head -1)" >"$dir/memori.txt" 2>&1
  [ ! -f "$dir/hasil.json" ] || live
  sw_vers >"$dir/mac.txt" 2>&1
  COPYFILE_DISABLE=1 tar -czf - -C "$dir" --exclude Pulse Mail.app --exclude data --exclude data2 --exclude WebKit . | ssh -T build-server "cat >$to/masuk && mv $to/masuk $to/hasil-\$(date +%H%M%S).tgz" || { echo "Gagal mengirim hasil."; return 1; }
  if [ -f "$dir/hasil.json" ]; then
    echo "Selesai. Mac bebas dipakai. Jendelanya boleh dicoba, tutup dengan Cmd-Q."
  else
    echo "Selesai, tetapi app uji berhenti sendiri. Catatannya sudah terkirim, Mac bebas dipakai."
  fi
}
main
