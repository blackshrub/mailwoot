#!/bin/sh
# Runs on the test Mac: puts Pulse Mail into the Applications folder of the user, and the file from Google's console where Pulse Mail looks for it.
# Edison is called Email and sits in /Applications. It is never touched.
from=${MAIL_FROM:-/scratch/work/mail_app-out/PulseMail.tgz}
main() {
  app="$HOME/Applications/Pulse Mail.app"
  data="$HOME/Library/Application Support/local.email"
  if [ -e "$app" ] && ! grep -q '<string>local.email</string>' "$app/Contents/Info.plist" 2>/dev/null; then
    echo "Di $app sudah ada app lain bernama Pulse Mail. Tidak ada yang diubah."; return 1
  fi
  new=$(mktemp -d) || return 1
  ssh -T build-server "cat $from" </dev/null | tar -xzf - -C "$new" && [ -x "$new/Pulse Mail.app/Contents/MacOS/email" ] || { echo "Gagal mengambil app dari server."; return 1; }
  codesign --force -s - "$new/Pulse Mail.app" 2>/dev/null || { echo "macOS menolak menandatangani app."; return 1; }
  pkill -f "$app/Contents/MacOS/email" 2>/dev/null && sleep 1
  mkdir -p "$HOME/Applications" "$data" && chmod 700 "$data" && rm -rf "$app" && mv "$new/Pulse Mail.app" "$app" || { echo "Gagal memasang app."; return 1; }
  rmdir "$new"
  # The same app under its first name.
  old="$HOME/Applications/Email.app"
  if grep -q '<string>local.email</string>' "$old/Contents/Info.plist" 2>/dev/null; then
    pkill -f "$old/Contents/MacOS/email" 2>/dev/null; rm -rf "$old"
  fi
  echo "Pulse Mail terpasang di $app"
  key=$(ls -t "$HOME/Downloads"/client_secret_*.json 2>/dev/null | head -1)
  if [ -n "$key" ] && grep -q '"installed"' "$key"; then
    cp "$key" "$data/google.json" && chmod 600 "$data/google.json" && echo "Berkas Google sudah dipasang."
  elif [ -n "$key" ]; then
    echo "Berkas Google di Downloads bukan jenis Desktop app. Buat klien baru dengan jenis Desktop app, lalu jalankan perintah ini lagi."
  elif [ ! -f "$data/google.json" ]; then
    echo "Berkas Google belum ada di Downloads. Sesudah mengunduhnya, jalankan perintah ini lagi."
  fi
  open "$app"
  [ ! -f "$data/google.json" ] || echo "Di Pulse Mail, buka menu Pulse Mail di kiri atas, lalu Add Account..."
}
main
