#!/bin/sh
# Publishes what tools/mac/release.sh has made: a release on GitHub, and update.json on the website, by which every Mailwoot finds the new version.
# Runs on the server that has the website, and only when a release is decided. usage: tools/publish.sh <version> <file with the notes>
set -e
cd "$(dirname "$0")/.."
version=$1; notes=$2; out=${MAIL_OUT:-/scratch/work/mail_app-out}
[ -f "$notes" ] || { echo "usage: tools/publish.sh <version> <file with the notes>"; exit 1; }
[ -z "$(git status --porcelain)" ] && git fetch -q && [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || { echo "Commit and push first: the release is made from main."; exit 1; }
# The version stands in the program and in the app around it. A zip from another build would be offered for ever.
grep -q "^version = \"$version\"" mac/Cargo.toml && grep -A1 CFBundleShortVersionString mac/Info.plist | grep -q ">$version<" || { echo "mac/Cargo.toml and mac/Info.plist do not say $version."; exit 1; }
unzip -p "$out/Mailwoot.zip" Mailwoot.app/Contents/Info.plist | grep -A1 CFBundleShortVersionString | grep -q ">$version<" || { echo "Mailwoot.zip is not version $version. Run tools/mac/release.sh on the Mac."; exit 1; }
# Two builds can carry the same version. What was signed before the last build is not that build.
[ "$out/Mailwoot.dmg" -nt "$out/Mailwoot.tgz" ] && [ "$out/Mailwoot.zip" -nt "$out/Mailwoot.tgz" ] || { echo "The signed files are older than the last build. Run tools/mac/release.sh on the Mac."; exit 1; }
macos=$(grep -A1 LSMinimumSystemVersion mac/Info.plist | sed -n 's/.*<string>\(.*\)<\/string>.*/\1/p' | head -1)
gh release create "v$version" "$out/Mailwoot.dmg" "$out/Mailwoot.zip" --title "Mailwoot $version" --notes-file "$notes"
url="https://github.com/blackshrub/mailwoot/releases/download/v$version/Mailwoot.zip"
sum=$(sha256sum "$out/Mailwoot.zip" | cut -d' ' -f1)
# Only a file that people can really fetch is offered.
[ "$(curl -fsSL "$url" | sha256sum | cut -d' ' -f1)" = "$sum" ] || { echo "GitHub does not give the same zip back. Nothing was offered to the apps."; exit 1; }
printf '{"version":"%s","url":"%s","size":%s,"sha256":"%s","macos":"%s"}\n' "$version" "$url" "$(stat -c %s "$out/Mailwoot.zip")" "$sum" "$macos" > site/public/update.json.new
mv site/public/update.json.new site/public/update.json
echo "Mailwoot $version is out. Commit site/public/update.json."
