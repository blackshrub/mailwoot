#!/bin/sh
# Builds the Mac app on this Linux server: no Mac and no Apple files needed. Third-party build scripts run in the box, without network.
# usage: tools/mac/build.sh [check|build|clippy|licences]   result: Mailwoot.app and Mailwoot.tgz in /scratch/work/mail_app-out
set -e
root=$(cd "$(dirname "$0")/../.." && pwd)
kit=${MAC_KIT:-/scratch/work/mail_app-macbuild}
out=${MAIL_OUT:-/scratch/work/mail_app-out}
bin=$kit/rustup/toolchains/stable-x86_64-unknown-linux-gnu
# The folder goes when nobody has built for a day, and the box can only show what is there.
mkdir -p "$kit/target"
python3 -I "$root/tools/mac/stubs.py" "$kit/stub"
# Other stubs mean another link, which cargo does not know.
[ "$kit/target/aarch64-apple-darwin/ship/email" -nt "$root/tools/mac/stubs.py" ] || rm -f "$kit"/target/aarch64-apple-darwin/ship/deps/email-*
what=${1:-build}
# A check wants to be quick, and what goes to a Mac wants to be fast.
# MAIL_HOW=release makes one to look at in a third of the time. What is measured or published is always `ship`.
[ "$what" = build ] && how=${MAIL_HOW:-ship} || how=release
# The invented mail services of the tour come from the same source as the app that meets them.
[ "$what" != build ] || "$root/tools/test.sh" build --release -q -p trial &
boxed() { BOX_WORK=$root BOX_TARGET=$kit/target BOX_DIR=$root BOX_JOBS=24 BOX_ARGS="--ro-bind $kit/rustup $kit/rustup --bind $kit/cargo $kit/cargo --ro-bind $kit/stub $kit/stub \
 --setenv RUSTUP_HOME $kit/rustup --setenv CARGO_HOME $kit/cargo --setenv PATH $bin/bin:/usr/bin:/bin --setenv SDKROOT $kit/stub \
 --setenv MACOSX_DEPLOYMENT_TARGET 14.0 --setenv SQLITE3_LIB_DIR $kit/stub/usr/lib --setenv CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER $bin/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld \
 --setenv CARGO_ENCODED_RUSTFLAGS $(printf -- '-Clinker-flavor=ld64.lld\037-Clink-arg=-dead_strip_dylibs\037-Clink-arg=--error-limit=0\037-Clink-arg=-S\037-Clink-arg=-platform_version\037-Clink-arg=macos\037-Clink-arg=14.0\037-Clink-arg=27.0')" \
 /scratch/work/mail_app-tools/box.sh cargo "$@"; }
if [ "$what" = licences ]; then
    boxed tree --prefix none -e normal --target aarch64-apple-darwin -p email-mac > "$out/crates.txt"
    exec python3 -I "$root/tools/mac/licences.py" "$out/crates.txt" "$kit/cargo/registry/src" "$out/Licences.txt"
fi
boxed "$what" --profile $how --target aarch64-apple-darwin -p email-mac
[ "$what" = build ] || exit 0
"$0" licences
wait
app="$out/Mailwoot.app"
rm -rf "$app"; mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$kit/target/aarch64-apple-darwin/$how/email" "$app/Contents/MacOS/email"
cp "$root/mac/Info.plist" "$app/Contents/Info.plist"
# Assets.car is the layered icon, which only Apple's actool can make: tools/mac/tour.sh does so from Mailwoot.icon.
cp "$root/mac/Mailwoot.icns" "$root/mac/Assets.car" "$out/Licences.txt" "$app/Contents/Resources/"
rm -rf "$out/Mailwoot.icon"; cp -R "$root/mac/Mailwoot.icon" "$out/"
# Only Xcode can build the program that asks the model of macOS, so tour.sh and release.sh do so on a Mac.
cp "$root/mac/apple.swift" "$out/"
tar -C "$out" -czf "$out/Mailwoot.tgz" "Mailwoot.app"
# What the window of Mailwoot.dmg looks like, for tools/mac/release.sh.
tar -C "$root/tools/mac/disk" -czf "$out/Disk.tgz" lay.py ground.png ground@2x.png
ls -la "$out/Mailwoot.tgz"
