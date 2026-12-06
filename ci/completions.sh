#!/bin/sh
# Writes the completion files for bash, zsh and fish into DIR.
#
#   ci/completions.sh BIN DIR
#
# BIN is a sprcode that runs on this host (the scripts do not depend on the
# target). It is started as `sprcode` through PATH, so the files call `sprcode`
# and not the path of the build directory (see src/command/completion.rs).

. "$(dirname -- "$0")/common.sh"

[ $# -eq 2 ] || fail "usage: ci/completions.sh BIN DIR"
bin_dir=$(CDPATH='' cd -- "$(dirname -- "$1")" && pwd)
[ "$(basename -- "$1")" = sprcode ] || fail "BIN must be named sprcode: $1"
mkdir -p "$2"

PATH="$bin_dir:$PATH" sprcode completion bash >"$2/sprcode.bash"
PATH="$bin_dir:$PATH" sprcode completion zsh >"$2/_sprcode"
PATH="$bin_dir:$PATH" sprcode completion fish >"$2/sprcode.fish"

if grep -q "$bin_dir" "$2/sprcode.bash" "$2/_sprcode" "$2/sprcode.fish"; then
    fail "completion files name the build directory $bin_dir"
fi
