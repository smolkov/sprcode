#!/bin/sh
# The licence texts a release of TARGET must ship: of the crates in the
# binary, the grammars (licenses/grammars.md), and the Rust standard library
# and musl (licenses/runtime.md).
#
#   ci/licenses.sh TARGET FILE
#
# Writes FILE. Needs cargo-about. Where it finds no text for a licence of a
# crate, it would fill in a template without the copyright holder; instead
# the licence files of that crate are added whole, and a crate without any
# fails. SPRCODE_LICENSES_DIR replaces licenses/, for tests.

. "$(dirname -- "$0")/common.sh"

[ $# -eq 2 ] || fail "usage: ci/licenses.sh TARGET FILE"
target=$1
out=$2
dir=${SPRCODE_LICENSES_DIR:-licenses}

for f in "$dir/grammars.md" "$dir/runtime.md"; do
    [ -s "$f" ] || fail "$f is missing or empty"
done
# The standard library changes with the toolchain, so its notices are
# reviewed with each new version.
rust=$(toolchain_version)
grep -qxF "Reviewed for Rust $rust." "$dir/runtime.md" \
    || fail "$dir/runtime.md is not reviewed for Rust $rust; compare it with COPYRIGHT-library.html of the toolchain, then change its \"Reviewed for\" line"
command -v cargo-about >/dev/null 2>&1 \
    || fail "cargo-about is not installed: cargo install --locked --features cli cargo-about@$CARGO_ABOUT_VERSION"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM
say "licences of the crates of $target"
cargo about generate --locked --fail --target "$target" \
    --config ci/about.toml --output-file "$work/crates" ci/about.hbs >&2
grep -q '^- ' "$work/crates" || fail "cargo-about listed no crates"

{
    printf '# Third-party licences\n\n'
    printf 'The `sprcode` binary for %s contains the software below.\n\n' "$target"
    printf '## Crates\n\n'
    grep -v '^@no-text ' "$work/crates"
} >"$work/all"

grep '^@no-text ' "$work/crates" | sort -u >"$work/no-text" || true
while read -r _ name version manifest; do
    found=0
    for f in "${manifest%/*}"/LICEN[CS]E* "${manifest%/*}"/COPYING* "${manifest%/*}"/NOTICE*; do
        [ -f "$f" ] || continue
        found=1
        {
            printf '%s\n' '--------------------------------------------------------------------------------'
            printf '%s of %s %s\n\n' "${f##*/}" "$name" "$version"
            cat "$f"
            printf '\n\n'
        } >>"$work/all"
    done
    [ "$found" = 1 ] || fail "$name $version has no licence file: its text cannot be shipped"
done <"$work/no-text"

{
    cat "$dir/runtime.md"
    printf '\n'
    cat "$dir/grammars.md"
} >>"$work/all"
mkdir -p "$(dirname -- "$out")"
cp "$work/all" "$out"
say "wrote $out: $(wc -c <"$out" | tr -d ' ') bytes"
