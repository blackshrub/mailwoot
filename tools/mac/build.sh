#!/bin/sh
# Builds the Mac app on this Linux server: no Mac and no Apple files needed. Third-party build scripts run in the box, without network.
# usage: tools/mac/build.sh [check|build|clippy]   result: Pulse Mail.app and PulseMail.tgz in /scratch/work/mail_app-out
set -e
root=$(cd "$(dirname "$0")/../.." && pwd)
kit=${MAC_KIT:-/scratch/work/mail_app-macbuild}
out=${MAIL_OUT:-/scratch/work/mail_app-out}
bin=$kit/rustup/toolchains/stable-x86_64-unknown-linux-gnu
[ -f "$kit/stub/System/Library/Frameworks/ImageIO.framework/ImageIO.tbd" ] || python3 -I "$root/tools/mac/stubs.py" "$kit/stub"
what=${1:-build}
BOX_WORK=$root BOX_TARGET=$kit/target BOX_DIR=$root BOX_JOBS=24 BOX_ARGS="--ro-bind $kit/rustup $kit/rustup --bind $kit/cargo $kit/cargo --ro-bind $kit/stub $kit/stub \
 --setenv RUSTUP_HOME $kit/rustup --setenv CARGO_HOME $kit/cargo --setenv PATH $bin/bin:/usr/bin:/bin --setenv SDKROOT $kit/stub \
 --setenv MACOSX_DEPLOYMENT_TARGET 14.0 --setenv SQLITE3_LIB_DIR $kit/stub/usr/lib --setenv CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER $bin/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld \
 --setenv CARGO_ENCODED_RUSTFLAGS $(printf -- '-Clinker-flavor=ld64.lld\037-Clink-arg=-undefined\037-Clink-arg=dynamic_lookup\037-Clink-arg=-S\037-Clink-arg=-platform_version\037-Clink-arg=macos\037-Clink-arg=14.0\037-Clink-arg=27.0')" \
 /scratch/work/mail_app-tools/box.sh cargo "$what" --release --target aarch64-apple-darwin -p email-mac
[ "$what" = build ] || exit 0
app="$out/Pulse Mail.app"
rm -rf "$app"; mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$kit/target/aarch64-apple-darwin/release/email" "$app/Contents/MacOS/email"
cp "$root/mac/Info.plist" "$app/Contents/Info.plist"
# Assets.car is the layered icon, which only Apple's actool can make: tools/mac/tour.sh does so from PulseMail.icon.
cp "$root/mac/PulseMail.icns" "$root/mac/Assets.car" "$app/Contents/Resources/"
rm -rf "$out/PulseMail.icon"; cp -R "$root/mac/PulseMail.icon" "$out/"
tar -C "$out" -czf "$out/PulseMail.tgz" "Pulse Mail.app"
ls -la "$out/PulseMail.tgz"
