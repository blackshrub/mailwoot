#!/bin/sh
# Tries the engine against the invented Gmail, or with `imap` against an invented service that speaks IMAP and SMTP.
# usage: tools/trial.sh [imap] <runs> [first seed]
# Separate processes, because threads of one process wait for each other in SQLite: 300 runs took 22 s that way and take 2 s like this.
kind= && [ "$1" = imap ] && kind=imap && shift
cd "$(dirname "$0")/.." && tools/test.sh build -q --release -p trial || exit 1
trial=${MAC_KIT:-/scratch/work/mail_app-macbuild}/target-server/release/trial
TMPDIR=$(mktemp -d /dev/shm/trial.XXXXXX) && export TMPDIR && trap 'rm -rf "$TMPDIR"' EXIT
seq "${2:-1}" 10 "$((${2:-1} + $1 - 1))" | nice xargs -P "$(($(nproc) / 2))" -I{} "$trial" $kind 10 {} | awk '
    /panicked|never comes/ { bad++ }
    /^seed/ { if (shown++ < 12) print substr($0, 1, 330); next }
    / runs are bad$/ { bad += $1; next }
    / runs: / { runs += $1; clicks += $3; sent += $5; lost += $8; killed += $11; next }
    { print }
    END { print runs " runs: " clicks " clicks, " sent " mails sent, " lost " answers lost, " killed " times killed, " bad + 0 " bad"; exit bad > 0 || !runs }'
