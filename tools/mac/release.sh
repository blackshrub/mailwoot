#!/bin/sh
# Runs on a Mac with a "Developer ID Application" certificate: makes Mailwoot.dmg, which macOS opens without a warning,
# and Mailwoot.zip, which the app fetches to update itself, and sends both to the server.
# It publishes nothing. The app is built on the server before this, with tools/mac/build.sh.
# MAIL_SERVER is the name in ~/.ssh/config of the machine that builds the app. MAC_NOTARY_PROFILE is what `notarytool store-credentials` saved.
# MAIL_GOOGLE is the file of the Desktop app client from Google's console. It goes into the app and never into the repo.
# MAIL_MICROSOFT is the Application (client) ID from Microsoft Entra, which is no secret. Without it the app does not offer Microsoft.

# Tries it up to six times in about three minutes. What it said last is in the log.
again() {
  for wait in 0 5 15 30 60 60; do sleep "$wait"; "$@" >"$log" 2>&1 && return 0; done
  return 1
}
main() {
  server=${MAIL_SERVER:-build-server}; profile=${MAC_NOTARY_PROFILE:-}
  # The folder had another name until 23 December 2026, and install.sh, which moves it, runs after this.
  google=${MAIL_GOOGLE:-}
  for one in "$HOME/Library/Application Support/com.mailwoot.app/google.json" "$HOME/Library/Application Support/local.email/google.json" "$HOME/Downloads"/client_secret_*.json; do
    [ -n "$google" ] || ! grep -q '"installed"' "$one" 2>/dev/null || google=$one
  done
  [ -n "$profile" ] || { echo "Set MAC_NOTARY_PROFILE to the name of a saved notarytool profile."; return 1; }
  grep -q '"installed"' "$google" 2>/dev/null || { echo "There is no Google file for a desktop app, neither beside the mail nor in Downloads."; return 1; }
  name=$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)".*/\1/p' | grep -F "${MAC_SIGNER:-}" | sort -u)
  [ "$(printf '%s\n' "$name" | grep -c .)" = 1 ] || { echo "This needs exactly one valid Developer ID Application certificate in the keychain. With several, set MAC_SIGNER to a part of the name of the right one."; return 1; }
  # Its window remembers the ground by this path.
  disk=/Volumes/Mailwoot; open=
  # The disk of the last round is often still open, because this script opens it at its end.
  [ ! -d "$disk/Mailwoot.app" ] || hdiutil detach "$disk" >/dev/null 2>&1
  [ ! -e "$disk" ] || { echo "A disk called Mailwoot is open and in use. Eject it in Finder and start again."; return 1; }
  dir=$(mktemp -d) || return 1
  trap 'hdiutil detach "$dir/look" >/dev/null 2>&1; [ -z "$open" ] || hdiutil detach "$disk" >/dev/null 2>&1; rm -rf "$dir"' EXIT
  mkdir "$dir/disk" "$dir/disk/.ground" "$dir/look" "$dir/data" "$dir/tools"
  app="$dir/disk/Mailwoot.app"; dmg="$dir/Mailwoot.dmg"; log="$dir/log"

  echo "1/5 Fetching the app"
  ssh -T "$server" "cat /scratch/work/mail_app-out/Mailwoot.tgz" </dev/null | tar -xzf - -C "$dir/disk" && [ -x "$app/Contents/MacOS/email" ] || { echo "The app could not be fetched."; return 1; }
  ssh -T "$server" "cat /scratch/work/mail_app-out/Disk.tgz" </dev/null | tar -xzf - -C "$dir/tools" && [ -f "$dir/tools/lay.py" ] || { echo "What the disk looks like could not be fetched."; return 1; }
  ssh -T "$server" "cat /scratch/work/mail_app-out/apple.swift" </dev/null >"$dir/tools/apple.swift" && mkdir "$app/Contents/Helpers" &&
    xcrun swiftc -O -target arm64-apple-macos26.0 "$dir/tools/apple.swift" -o "$app/Contents/Helpers/apple" >"$log" 2>&1 || { cat "$log"; echo "The program for the model of macOS could not be built. It needs Xcode 26 or newer."; return 1; }
  # Only what signing in needs goes out to people. The name of the project, for one, is nobody's business.
  python3 -c 'import json, sys
own = json.load(open(sys.argv[1]))["installed"]
json.dump({"installed": {name: own[name] for name in ("client_id", "client_secret", "auth_uri", "token_uri")}}, open(sys.argv[2], "w"))' "$google" "$app/Contents/Resources/google.json" && chmod 644 "$app/Contents/Resources/google.json" && xattr -cr "$app" || return 1
  [ -z "${MAIL_MICROSOFT:-}" ] || { printf '{"client_id":"%s"}\n' "$MAIL_MICROSOFT" >"$app/Contents/Resources/microsoft.json" && chmod 644 "$app/Contents/Resources/microsoft.json"; } || return 1

  echo "2/5 Signing"
  # Without this macOS does not even ask the person whether the photos in Contacts may be used.
  printf '%s\n' '<?xml version="1.0" encoding="UTF-8"?>' '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">' \
    '<plist version="1.0"><dict><key>com.apple.security.personal-information.addressbook</key><true/></dict></plist>' >"$dir/rights.plist"
  { codesign --force --options runtime --timestamp --sign "$name" "$app/Contents/Helpers/apple" && codesign --force --options runtime --entitlements "$dir/rights.plist" --timestamp --sign "$name" "$app" && codesign --verify --strict "$app"; } >"$log" 2>&1 || { cat "$log"; return 1; }
  # The signed app has to start under the stricter rules of a download. It gets an empty folder and its own file for keys, so it touches no mail and no Keychain.
  echo '{}' >"$dir/keys"
  "$app/Contents/MacOS/email" --data "$dir/data" --keys "$dir/keys" >"$log" 2>&1 & run=$!
  sleep 4
  kill "$run" 2>/dev/null || { echo "The signed app does not stay open."; cat "$log"; return 1; }
  wait "$run" 2>/dev/null

  echo "3/5 Making the disk image"
  ln -s /Applications "$dir/disk/Applications"
  cp "$app/Contents/Resources/Mailwoot.icns" "$dir/disk/.VolumeIcon.icns" || return 1
  # Both sizes of the ground go into one file, so that it is sharp on every screen.
  { tiffutil -cathidpicheck "$dir/tools/ground.png" "$dir/tools/ground@2x.png" -out "$dir/disk/.ground/ground.tiff" &&
    hdiutil create -volname Mailwoot -srcfolder "$dir/disk" -fs APFS -format UDRW -size 80m "$dir/open.dmg" && hdiutil attach -nobrowse -noautoopen "$dir/open.dmg" && open=1; } >"$log" 2>&1 || { cat "$log"; return 1; }
  bookmark=$(osascript -l JavaScript -e "ObjC.import('Foundation'); \$.NSURL.fileURLWithPath('$disk/.ground/ground.tiff').bookmarkDataWithOptionsIncludingResourceValuesForKeysRelativeToURLError(0, \$(), \$(), null).base64EncodedStringWithOptions(0).js" 2>"$log")
  [ -n "$bookmark" ] || { cat "$log"; echo "macOS gave no bookmark for the ground of the window."; return 1; }
  # 04 in the ninth place says that the disk has an icon of its own.
  { python3 "$dir/tools/lay.py" "$disk" "$bookmark" && xattr -wx com.apple.FinderInfo 0000000000000000040000000000000000000000000000000000000000000000 "$disk" &&
    { hdiutil detach "$disk" || { sleep 3; hdiutil detach -force "$disk"; }; }; } >"$log" 2>&1 || { cat "$log"; return 1; }
  open=
  { hdiutil convert "$dir/open.dmg" -format ULMO -o "$dmg" && codesign --timestamp --sign "$name" "$dmg"; } >"$log" 2>&1 || { cat "$log"; return 1; }

  echo "4/5 Apple checks it, which takes a few minutes"
  xcrun notarytool submit "$dmg" --keychain-profile "$profile" --wait >"$log" 2>&1
  grep -q 'status: Accepted' "$log" || {
    cat "$log"; id=$(sed -n 's/^ *id: //p' "$log" | head -1)
    [ -z "$id" ] || xcrun notarytool log "$id" --keychain-profile "$profile"
    return 1
  }
  # Apple has accepted it by now. What follows only fetches its answer, so a server that does not reply for a moment is asked again.
  { again xcrun stapler staple "$dmg" && again xcrun stapler validate "$dmg"; } || { cat "$log"; return 1; }
  # Apple's answer covers the app inside too. With it in the app an update starts without asking Apple again.
  { again xcrun stapler staple "$app" && ditto -c -k --keepParent "$app" "$dir/Mailwoot.zip" >"$log" 2>&1; } || { cat "$log"; return 1; }

  echo "5/5 Opening it the way a download is opened"
  { spctl --assess --type open --context context:primary-signature -v "$dmg" && hdiutil attach -nobrowse -readonly -mountpoint "$dir/look" "$dmg" &&
    spctl --assess --type execute -v "$dir/look/Mailwoot.app"; } >"$log" 2>&1 || { cat "$log"; return 1; }
  for file in Mailwoot.dmg Mailwoot.zip; do
    ssh -T "$server" "cat >/scratch/work/mail_app-out/$file.new && mv /scratch/work/mail_app-out/$file.new /scratch/work/mail_app-out/$file" <"$dir/$file" || { echo "$file could not be sent."; return 1; }
  done
  # Whoever makes a release sees what everybody will see. The file in Downloads is the real one.
  hdiutil detach "$dir/look" >/dev/null 2>&1; cp "$dmg" "$HOME/Downloads/Mailwoot.dmg" && open "$HOME/Downloads/Mailwoot.dmg"
  echo "Done: Mailwoot.dmg is signed, accepted by Apple and on the server. $(($(stat -f %z "$dmg") / 1000)) KB, SHA-256 $(shasum -a 256 "$dmg" | cut -c1-64)"
}
main
