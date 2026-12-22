#!/bin/sh
# Runs on the test Mac for about 100 seconds: what the app takes after the start, after 60 mails and out of sight, once as it is and once
# with the colours that macOS picks. Invented mail only, in a cache folder of its own. No other app is touched.
main() {
  dir="$HOME/Library/Caches/local.email.trial/memori"
  rm -rf "$dir" && mkdir -p "$dir/hasil" || return 1
  ssh -T build-server "cat /scratch/work/mail_app-out/PulseMail.tgz" </dev/null | tar -xzf - -C "$dir" || { echo "Gagal mengambil app uji dari server."; return 1; }
  plutil -replace CFBundleIdentifier -string local.email.trial "$dir/Pulse Mail.app/Contents/Info.plist"
  codesign --force -s - "$dir/Pulse Mail.app" 2>/dev/null
  echo "Mengisi email tiruan, lalu jendela uji terbuka dan tertutup sendiri dua kali. Sekitar 100 detik."
  "$dir/Pulse Mail.app/Contents/MacOS/email" --contoh "$dir/data" --jumlah 60000 2>"$dir/hasil/isi.txt" || return 1
  for kind in biasa warna; do
    [ $kind = warna ] && more="--warna 16" || more=
    "$dir/Pulse Mail.app/Contents/MacOS/email" --data "$dir/data" --memori "$dir/hasil/$kind.json" $more 2>"$dir/hasil/$kind.txt" &
    app=$!; n=0
    while [ ! -f "$dir/hasil/$kind.json.siap" ] && kill -0 $app 2>/dev/null && [ $n -lt 40 ]; do sleep 1; n=$((n + 1)); done
    vmmap -summary $app >"$dir/hasil/$kind-vmmap.txt" 2>&1
    footprint $app >"$dir/hasil/$kind-footprint.txt" 2>&1
    while kill -0 $app 2>/dev/null && [ $n -lt 70 ]; do sleep 1; n=$((n + 1)); done
    kill $app 2>/dev/null
  done
  COPYFILE_DISABLE=1 tar -czf - -C "$dir" hasil | ssh -T build-server "cat >/scratch/work/mail_app-hasil/masuk && mv /scratch/work/mail_app-hasil/masuk /scratch/work/mail_app-hasil/memori-\$(date +%H%M%S).tgz" || { echo "Gagal mengirim hasil."; return 1; }
  rm -rf "$dir"
  echo "Selesai."
}
main
