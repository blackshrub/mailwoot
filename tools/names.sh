#!/bin/sh
# Signs the names that the app warns about (tools/names.txt) and puts them on the website, where every Mailwoot fetches them with its look for a new
# version. The key stays outside the repo. usage: tools/names.sh
set -e
cd "$(dirname "$0")/.."
key=${NAMES_KEY:-$HOME/.config/mailwoot/names.pem}
out=site/public/names.txt
{ openssl dgst -sha256 -sign "$key" tools/names.txt | od -An -v -tx1 | tr -d ' \n'; echo; cat tools/names.txt; } > "$out.new"
mv "$out.new" "$out"
# What a Mac will do with it.
open=$(mktemp -d); trap 'rm -rf "$open"' EXIT
openssl ec -in "$key" -pubout -out "$open/key" 2>/dev/null
head -1 "$out" | perl -ne 'chomp; print pack("H*", $_)' > "$open/sign"; tail -n +2 "$out" > "$open/text"
openssl dgst -sha256 -verify "$open/key" -signature "$open/sign" "$open/text"
