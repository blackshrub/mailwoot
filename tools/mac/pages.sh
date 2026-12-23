#!/bin/sh
# MAIL_SERVER is the name in ~/.ssh/config of the machine that builds the app.
# Runs on the test Mac: our engine and WebKit draw the same public templates without a window, and the results go back to the server.
# MAIL_SET is another folder of mails beside the templates. It works only in its own cache folder. No mail account, no setting and no other app is touched.
main() {
  set=${MAIL_SET:-mail4}
  dir="$HOME/Library/Caches/com.mailwoot.trial/pages"
  rm -rf "$dir" && mkdir -p "$dir/results" || return 1
  ssh -T "${MAIL_SERVER:-build-server}" "cat ${MAIL_FROM:-/scratch/work/mail_app-out/Mailwoot.tgz}" </dev/null | tar -xzf - -C "$dir" || { echo "The test app could not be fetched from the server."; return 1; }
  ssh -T "${MAIL_SERVER:-build-server}" "tar -C /scratch/work/mail_app-race -chzf - $set" </dev/null | tar -xzf - -C "$dir" || { echo "The templates could not be fetched."; return 1; }
  plutil -replace CFBundleIdentifier -string com.mailwoot.trial "$dir/Mailwoot.app/Contents/Info.plist"
  codesign --force -s - "$dir/Mailwoot.app" 2>"$dir/results/notes.txt"
  echo "Drawing $(ls "$dir/$set" | wc -l | tr -d ' ') mails, about a minute. No window opens."
  "$dir/Mailwoot.app/Contents/MacOS/email" --pages "$dir/$set" --out "$dir/results" 2>>"$dir/results/notes.txt" &
  app=$!; n=0
  while kill -0 $app 2>/dev/null && [ $n -lt 200 ]; do sleep 1; n=$((n + 1)); done
  kill $app 2>/dev/null
  sw_vers >"$dir/results/mac.txt" 2>&1; sysctl -n machdep.cpu.brand_string >>"$dir/results/mac.txt"
  COPYFILE_DISABLE=1 tar -czf - -C "$dir" results | ssh -T "${MAIL_SERVER:-build-server}" "cat >/scratch/work/mail_app-results/incoming && mv /scratch/work/mail_app-results/incoming /scratch/work/mail_app-results/pages-\$(date +%H%M%S).tgz" || { echo "The results could not be sent."; return 1; }
  rm -rf "$dir"
  echo "Done."
}
main
