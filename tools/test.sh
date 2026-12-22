#!/bin/sh
# Runs the engine's checks on this server, in the box without network. usage: tools/test.sh [cargo arguments, default: test --release -p engine -p sample -p trial]
set -e
root=$(cd "$(dirname "$0")/.." && pwd)
kit=${MAC_KIT:-/scratch/work/mail_app-macbuild}
bin=$kit/rustup/toolchains/stable-x86_64-unknown-linux-gnu
[ $# -gt 0 ] || set -- test --release -q -p engine -p sample -p trial
BOX_WORK=$root BOX_TARGET=$kit/target-server BOX_DIR=$root BOX_JOBS=24 BOX_ARGS="--ro-bind $kit/rustup $kit/rustup --bind $kit/cargo $kit/cargo \
 --setenv RUSTUP_HOME $kit/rustup --setenv CARGO_HOME $kit/cargo --setenv PATH $bin/bin:/usr/bin:/bin $BOX_EXTRA" exec /scratch/work/mail_app-tools/box.sh cargo "$@"
