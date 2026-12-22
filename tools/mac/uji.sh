#!/bin/sh
# Runs on the test Mac: fetches the trial app, lets it fill a folder with invented mail, measure itself for about two minutes, and sends the figures back.
# It works only in its own cache folder. No mail account, no setting and no other app is touched.
from=${MAIL_FROM:-/scratch/work/mail_app-app/out/Email.tgz}
to=/scratch/work/mail_app-hasil
main() {
  dir="$HOME/Library/Caches/local.email.trial"
  pkill -f "$dir/Email.app/Contents/MacOS/email" 2>/dev/null
  rm -rf "$dir" && mkdir -p "$dir" || return 1
  ssh -T build-server "cat $from" </dev/null | tar -xzf - -C "$dir" || { echo "Gagal mengambil app uji dari server."; return 1; }
  codesign --force -s - "$dir/Email.app" 2>>"$dir/catatan.txt"
  echo "Menyiapkan 230.000 email karangan (sekitar 400 MB). Mac masih boleh dipakai."
  start=$(date +%s)
  "$dir/Email.app/Contents/MacOS/email" --contoh "$dir/data" 2>"$dir/isi.txt" || { cat "$dir/isi.txt"; return 1; }
  echo "$(($(date +%s) - start)) detik untuk 230000 email" >>"$dir/isi.txt"
  du -sk "$dir/data"/* >>"$dir/isi.txt"
  echo "Jendela email akan terbuka dan bergerak sendiri sekitar 1 menit."
  echo "Mohon jangan sentuh Mac sampai muncul tulisan Selesai di sini."
  open -n --stdout "$dir/catatan.txt" --stderr "$dir/catatan.txt" "$dir/Email.app" --args --data "$dir/data" --uji "$dir/hasil.json" 2>>"$dir/buka.txt"
  n=0
  while [ ! -f "$dir/hasil.json" ] && [ $n -lt 150 ]; do
    sleep 1; n=$((n + 1))
    [ $n -lt 8 ] || pgrep -f "$dir/Email.app/Contents/MacOS/email" >/dev/null || break
  done
  if [ ! -f "$dir/hasil.json" ]; then
    sleep 4
    crash=$(find "$HOME/Library/Logs/DiagnosticReports" -name 'email-*.ips' -mmin -5 2>/dev/null | tail -1)
    [ -z "$crash" ] || cp "$crash" "$dir/berhenti.ips"
  fi
  sw_vers >"$dir/mac.txt" 2>&1
  COPYFILE_DISABLE=1 tar -czf - -C "$dir" --exclude Email.app --exclude data --exclude WebKit . | ssh -T build-server "cat >$to/masuk && mv $to/masuk $to/hasil-\$(date +%H%M%S).tgz" || { echo "Gagal mengirim hasil."; return 1; }
  if [ -f "$dir/hasil.json" ]; then
    echo "Selesai. Mac bebas dipakai. Jendelanya boleh dicoba, tutup dengan Cmd-Q."
  else
    echo "Selesai, tetapi app uji berhenti sendiri. Catatannya sudah terkirim, Mac bebas dipakai."
  fi
}
main
