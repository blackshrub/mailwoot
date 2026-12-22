#!/bin/sh
# MAIL_SERVER is the name in ~/.ssh/config of the machine that builds the app.
# Runs on the test Mac: puts Pulse Mail into the Applications folder of the user, and the file from Google's console where Pulse Mail looks for it.
# Edison is called Email and sits in /Applications. It is never touched.
from=${MAIL_FROM:-/scratch/work/mail_app-out/PulseMail.tgz}
main() {
  app="$HOME/Applications/Pulse Mail.app"
  data="$HOME/Library/Application Support/local.email"
  if [ -e "$app" ] && ! grep -q '<string>local.email</string>' "$app/Contents/Info.plist" 2>/dev/null; then
    echo "Another app called Pulse Mail is already at $app. Nothing was changed."; return 1
  fi
  new=$(mktemp -d) || return 1
  ssh -T "${MAIL_SERVER:-build-server}" "cat $from" </dev/null | tar -xzf - -C "$new" && [ -x "$new/Pulse Mail.app/Contents/MacOS/email" ] || { echo "The app could not be fetched from the server."; return 1; }
  codesign --force -s - "$new/Pulse Mail.app" 2>/dev/null || { echo "macOS refused to sign the app."; return 1; }
  pkill -f "$app/Contents/MacOS/email" 2>/dev/null && sleep 1
  mkdir -p "$HOME/Applications" "$data" && chmod 700 "$data" && rm -rf "$app" && mv "$new/Pulse Mail.app" "$app" || { echo "The app could not be installed."; return 1; }
  rmdir "$new"
  # The same app under its first name.
  old="$HOME/Applications/Email.app"
  if grep -q '<string>local.email</string>' "$old/Contents/Info.plist" 2>/dev/null; then
    pkill -f "$old/Contents/MacOS/email" 2>/dev/null; rm -rf "$old"
  fi
  echo "Pulse Mail is installed at $app"
  key=$(ls -t "$HOME/Downloads"/client_secret_*.json 2>/dev/null | head -1)
  if [ -n "$key" ] && grep -q '"installed"' "$key"; then
    cp "$key" "$data/google.json" && chmod 600 "$data/google.json" && echo "The Google file is in place."
  elif [ -n "$key" ]; then
    echo "The Google file in Downloads is not of the type Desktop app. Make a new client of that type, then run this command again."
  elif [ ! -f "$data/google.json" ]; then
    echo "There is no Google file in Downloads yet. Download it, then run this command again."
  fi
  open "$app"
  [ ! -f "$data/google.json" ] || echo "In Pulse Mail, open the Pulse Mail menu at the top left, then Add Account..."
}
main
