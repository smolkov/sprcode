#!/bin/sh
# Installs a Debian package in this (throw-away, root) container, checks it,
# and removes it again.
#
#   ci/deb-test.sh DEB
#
# Run it in debian:stable-slim or ubuntu:24.04, never on a machine you use:
# it installs and removes packages.

set -eu

[ $# -eq 1 ] || { echo "usage: ci/deb-test.sh DEB" >&2; exit 1; }
deb=$1
[ "$(id -u)" = 0 ] || { echo "ci/deb-test.sh must run as root in a container" >&2; exit 1; }
case "$deb" in /*) ;; *) deb="$PWD/$deb" ;; esac

fail() {
    echo "ci: error: $*" >&2
    exit 1
}

export DEBIAN_FRONTEND=noninteractive

# A stand-in for the package of the old name (RFC 0051): installing sprcode
# must remove it.
old=$(mktemp -d)
mkdir -p "$old/DEBIAN" "$old/usr/bin"
printf '#!/bin/sh\n' >"$old/usr/bin/codeagent"
chmod 755 "$old/usr/bin/codeagent"
printf '%s\n' 'Package: codeagent' 'Version: 1.1.0-1' 'Architecture: all' \
    'Maintainer: ci <ci@localhost>' 'Description: old name of sprcode' \
    >"$old/DEBIAN/control"
dpkg-deb --build "$old" "$old.deb" >/dev/null
dpkg -i "$old.deb" >/dev/null
rm -rf "$old" "$old.deb"

apt-get install -y --no-install-recommends "$deb"
! dpkg -s codeagent >/dev/null 2>&1 || fail "the old codeagent package is still installed"
[ ! -e /usr/bin/codeagent ] || fail "/usr/bin/codeagent is still there"

files="/usr/bin/sprcode
/usr/share/bash-completion/completions/sprcode
/usr/share/zsh/vendor-completions/_sprcode
/usr/share/fish/vendor_completions.d/sprcode.fish"
for f in $files; do
    [ -e "$f" ] || fail "$f is not installed"
done
# Slim images leave out /usr/share/doc when installing, so the documents are
# checked in the package itself.
docs="./usr/share/doc/sprcode/README.md
./usr/share/doc/sprcode/docs/install.md
./usr/share/doc/sprcode/docs/assets/logo.svg
./usr/share/doc/sprcode/changelog.gz
./usr/share/doc/sprcode/changelog.Debian.gz
./usr/share/doc/sprcode/copyright"
listing=$(dpkg-deb -c "$deb" | awk '{print $6}')
for f in $docs; do
    printf '%s\n' "$listing" | grep -qxF "$f" || fail "${f#.} is not in the package"
done

# The licence texts of what is linked in: one crate, the runtime, the grammars.
copyright=$(dpkg-deb --fsys-tarfile "$deb" | tar -xO ./usr/share/doc/sprcode/copyright)
for text in '- tokio ' 'Rich Felker' 'Licences of the grammars'; do
    printf '%s\n' "$copyright" | grep -qF -- "$text" || fail "the copyright file lacks '$text'"
done

version=$(dpkg-deb -f "$deb" Version)
shown=$(sprcode --version)
upstream=$(echo "${version%-*}" | sed 's/~/-/')
case "$shown" in
    "sprcode $upstream"*) echo "ci: $shown" >&2 ;;
    *) fail "sprcode --version says '$shown', the package is $version" ;;
esac

grep -q 'COMPLETE="bash"' /usr/share/bash-completion/completions/sprcode \
    || fail "the bash completion does not call sprcode"
if grep -q '/target/' /usr/share/bash-completion/completions/sprcode; then
    fail "the bash completion names a build directory"
fi
if command -v bash >/dev/null 2>&1; then
    bash -c '. /usr/share/bash-completion/completions/sprcode && complete -p sprcode' >/dev/null \
        || fail "bash does not register the completion"
fi

apt-get remove -y --purge sprcode
for f in $files; do
    [ ! -e "$f" ] || fail "$f is left after removing the package"
done
echo "ci: $deb installs, runs and removes cleanly" >&2
