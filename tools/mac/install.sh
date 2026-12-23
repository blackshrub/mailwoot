#!/bin/sh
# MAIL_SERVER is the name in ~/.ssh/config of the machine that builds the app.
# Runs on the test Mac: puts Mailwoot into the Applications folder of the user, and the file from Google's console where Mailwoot looks for it.
# Edison is called Email and sits in /Applications. It is never touched.
from=${MAIL_FROM:-/scratch/work/mail_app-out/Mailwoot.tgz}
main() {
  app="$HOME/Applications/Mailwoot.app"
  data="$HOME/Library/Application Support/com.mailwoot.app"; before="$HOME/Library/Application Support/local.email"
  # Both names of the app: local.email is what it was called for macOS until 23 December 2026.
  ours='<string>(local\.email|com\.mailwoot\.app)</string>'
  if [ -e "$app" ] && ! grep -Eq "$ours" "$app/Contents/Info.plist" 2>/dev/null; then
    echo "Another app called Mailwoot is already at $app. Nothing was changed."; return 1
  fi
  new=$(mktemp -d) || return 1
  # A zip is what tools/mac/release.sh has signed, and stays as it is. An app right from the build is signed here, for this Mac only.
  case $from in
    *.zip) ssh -T "${MAIL_SERVER:-build-server}" "cat $from" </dev/null >"$new.zip" && ditto -x -k "$new.zip" "$new"; rm -f "$new.zip" ;;
    *) ssh -T "${MAIL_SERVER:-build-server}" "cat $from" </dev/null | tar -xzf - -C "$new" ;;
  esac
  [ -x "$new/Mailwoot.app/Contents/MacOS/email" ] || { echo "The app could not be fetched from the server."; return 1; }
  case $from in
    *.zip) codesign --verify --strict "$new/Mailwoot.app" 2>/dev/null ;;
    *) codesign --force -s - "$new/Mailwoot.app" 2>/dev/null ;;
  esac || { echo "The app has no good signature. Nothing was changed."; return 1; }
  for name in Mailwoot "Pulse Mail" Email; do pkill -f "$HOME/Applications/$name.app/Contents/MacOS/email" 2>/dev/null; done
  sleep 1
  # The mail and the choices of the earlier name move over, so that nobody has to sign in again.
  if [ -d "$before" ] && [ ! -d "$data" ]; then
    mv "$before" "$data" || { echo "The mail could not be moved. Nothing was changed."; return 1; }
    defaults export local.email - 2>/dev/null | defaults import com.mailwoot.app - 2>/dev/null
  fi
  mkdir -p "$HOME/Applications" "$data" && chmod 700 "$data" && rm -rf "$app" && mv "$new/Mailwoot.app" "$app" || { echo "The app could not be installed."; return 1; }
  rmdir "$new"
  # The same app under its earlier names.
  for old in "$HOME/Applications/Email.app" "$HOME/Applications/Pulse Mail.app"; do
    if grep -Eq "$ours" "$old/Contents/Info.plist" 2>/dev/null; then
      pkill -f "$old/Contents/MacOS/email" 2>/dev/null; rm -rf "$old"
    fi
  done
  echo "Mailwoot is installed at $app"
  key=$(ls -t "$HOME/Downloads"/client_secret_*.json 2>/dev/null | head -1)
  if [ -n "$key" ] && grep -q '"installed"' "$key"; then
    cp "$key" "$data/google.json" && chmod 600 "$data/google.json" && echo "The Google file is in place."
  elif [ -n "$key" ]; then
    echo "The Google file in Downloads is not of the type Desktop app. Make a new client of that type, then run this command again."
  elif [ ! -f "$data/google.json" ]; then
    echo "There is no Google file in Downloads yet. Download it, then run this command again."
  fi
  open "$app"
  [ ! -f "$data/google.json" ] || echo "In Mailwoot, open the Mailwoot menu at the top left, then Add Account..."
}
main
