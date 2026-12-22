#!/bin/sh
# Runs on the test Mac: our engine and WebKit draw the same public templates without a window, and the results go back to the server.
# It works only in its own cache folder. No mail account, no setting and no other app is touched.
main() {
  dir="$HOME/Library/Caches/local.email.trial/halaman"
  rm -rf "$dir" && mkdir -p "$dir/hasil" || return 1
  ssh -T build-server "cat ${MAIL_FROM:-/scratch/work/mail_app-out/PulseMail.tgz}" </dev/null | tar -xzf - -C "$dir" || { echo "Gagal mengambil app uji dari server."; return 1; }
  ssh -T build-server "tar -C /scratch/work/adu-isi -czf - surat4" </dev/null | tar -xzf - -C "$dir" || { echo "Gagal mengambil templat."; return 1; }
  plutil -replace CFBundleIdentifier -string local.email.trial "$dir/Pulse Mail.app/Contents/Info.plist"
  codesign --force -s - "$dir/Pulse Mail.app" 2>"$dir/hasil/catatan.txt"
  echo "Menggambar 71 templat, sekitar 20 detik. Tidak ada jendela yang terbuka."
  "$dir/Pulse Mail.app/Contents/MacOS/email" --halaman "$dir/surat4" --hasil "$dir/hasil" 2>>"$dir/hasil/catatan.txt" &
  app=$!; n=0
  while kill -0 $app 2>/dev/null && [ $n -lt 80 ]; do sleep 1; n=$((n + 1)); done
  kill $app 2>/dev/null
  sw_vers >"$dir/hasil/mac.txt" 2>&1; sysctl -n machdep.cpu.brand_string >>"$dir/hasil/mac.txt"
  COPYFILE_DISABLE=1 tar -czf - -C "$dir" hasil | ssh -T build-server "cat >/scratch/work/mail_app-hasil/masuk && mv /scratch/work/mail_app-hasil/masuk /scratch/work/mail_app-hasil/halaman-\$(date +%H%M%S).tgz" || { echo "Gagal mengirim hasil."; return 1; }
  rm -rf "$dir"
  echo "Selesai."
}
main
