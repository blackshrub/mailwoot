#!/bin/sh
# Runs on a Mac with a "Developer ID Application" certificate: makes Mailwoot.dmg, which macOS opens without a warning,
# and Mailwoot.zip, which the app fetches to update itself, and sends both to the server.
# It publishes nothing. The app is built on the server before this, with tools/mac/build.sh.
# MAIL_SERVER is the name in ~/.ssh/config of the machine that builds the app. MAC_NOTARY_PROFILE is what `notarytool store-credentials` saved.
# MAIL_GOOGLE is the file of the Desktop app client from Google's console. It goes into the app and never into the repo.
main() {
  server=${MAIL_SERVER:-build-server}; profile=${MAC_NOTARY_PROFILE:-}
  # The folder had another name until 23 December 2026, and install.sh, which moves it, runs after this.
  google=${MAIL_GOOGLE:-}
  for one in "$HOME/Library/Application Support/com.mailwoot.app/google.json" "$HOME/Library/Application Support/local.email/google.json" "$HOME/Downloads"/client_secret_*.json; do
    [ -n "$google" ] || ! grep -q '"installed"' "$one" 2>/dev/null || google=$one
  done
  [ -n "$profile" ] || { echo "Set MAC_NOTARY_PROFILE to the name of a saved notarytool profile."; return 1; }
  grep -q '"installed"' "$google" 2>/dev/null || { echo "There is no Google file for a desktop app, neither beside the mail nor in Downloads."; return 1; }
  name=$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)".*/\1/p' | sort -u)
  [ "$(printf '%s\n' "$name" | grep -c .)" = 1 ] || { echo "This needs exactly one valid Developer ID Application certificate in the keychain."; return 1; }
  dir=$(mktemp -d) || return 1
  trap 'hdiutil detach "$dir/look" >/dev/null 2>&1; rm -rf "$dir"' EXIT
  mkdir "$dir/disk" "$dir/look" "$dir/data"
  app="$dir/disk/Mailwoot.app"; dmg="$dir/Mailwoot.dmg"; log="$dir/log"

  echo "1/5 Fetching the app"
  ssh -T "$server" "cat /scratch/work/mail_app-out/Mailwoot.tgz" </dev/null | tar -xzf - -C "$dir/disk" && [ -x "$app/Contents/MacOS/email" ] || { echo "The app could not be fetched."; return 1; }
  cp "$google" "$app/Contents/Resources/google.json" && chmod 644 "$app/Contents/Resources/google.json" && xattr -cr "$app" || return 1

  echo "2/5 Signing"
  { codesign --force --options runtime --timestamp --sign "$name" "$app" && codesign --verify --strict "$app"; } >"$log" 2>&1 || { cat "$log"; return 1; }
  # The signed app has to start under the stricter rules of a download. It gets an empty folder and its own file for keys, so it touches no mail and no Keychain.
  "$app/Contents/MacOS/email" --data "$dir/data" --keys "$dir/keys" >"$log" 2>&1 & run=$!
  sleep 4
  kill "$run" 2>/dev/null || { echo "The signed app does not stay open."; cat "$log"; return 1; }
  wait "$run" 2>/dev/null

  echo "3/5 Making the disk image"
  ln -s /Applications "$dir/disk/Applications"
  { hdiutil create -volname Mailwoot -srcfolder "$dir/disk" -fs APFS -format ULMO "$dmg" && codesign --timestamp --sign "$name" "$dmg"; } >"$log" 2>&1 || { cat "$log"; return 1; }

  echo "4/5 Apple checks it, which takes a few minutes"
  xcrun notarytool submit "$dmg" --keychain-profile "$profile" --wait >"$log" 2>&1
  grep -q 'status: Accepted' "$log" || {
    cat "$log"; id=$(sed -n 's/^ *id: //p' "$log" | head -1)
    [ -z "$id" ] || xcrun notarytool log "$id" --keychain-profile "$profile"
    return 1
  }
  for wait in 0 5 15 30; do sleep "$wait"; xcrun stapler staple "$dmg" >"$log" 2>&1 && break; done
  xcrun stapler validate "$dmg" >"$log" 2>&1 || { cat "$log"; return 1; }
  # Apple's answer covers the app inside too. With it in the app an update starts without asking Apple again.
  { xcrun stapler staple "$app" && ditto -c -k --keepParent "$app" "$dir/Mailwoot.zip"; } >"$log" 2>&1 || { cat "$log"; return 1; }

  echo "5/5 Opening it the way a download is opened"
  { spctl --assess --type open --context context:primary-signature -v "$dmg" && hdiutil attach -nobrowse -readonly -mountpoint "$dir/look" "$dmg" &&
    spctl --assess --type execute -v "$dir/look/Mailwoot.app"; } >"$log" 2>&1 || { cat "$log"; return 1; }
  for file in Mailwoot.dmg Mailwoot.zip; do
    ssh -T "$server" "cat >/scratch/work/mail_app-out/$file.new && mv /scratch/work/mail_app-out/$file.new /scratch/work/mail_app-out/$file" <"$dir/$file" || { echo "$file could not be sent."; return 1; }
  done
  echo "Done: Mailwoot.dmg is signed, accepted by Apple and on the server. $(($(stat -f %z "$dmg") / 1000)) KB, SHA-256 $(shasum -a 256 "$dmg" | cut -c1-64)"
}
main
