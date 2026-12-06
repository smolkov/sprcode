#!/bin/sh
# Prints the path of a sprcode that runs on this host, for TARGET's files:
# $SPRCODE_HOST_BIN if set, the target's own binary when it runs here, or a
# debug build for the host (completion scripts are the same for every
# target).
#
#   ci/host-bin.sh TARGET

. "$(dirname -- "$0")/common.sh"

[ $# -eq 1 ] || fail "usage: ci/host-bin.sh TARGET"
if [ -n "${SPRCODE_HOST_BIN:-}" ]; then
    [ -x "$SPRCODE_HOST_BIN" ] || fail "SPRCODE_HOST_BIN=$SPRCODE_HOST_BIN is not a program"
    printf '%s\n' "$SPRCODE_HOST_BIN"
elif runs_here "$1" && [ -x "target/$1/release/sprcode" ]; then
    printf '%s\n' "target/$1/release/sprcode"
else
    cargo build --locked --quiet >&2
    printf '%s\n' "target/debug/sprcode"
fi
