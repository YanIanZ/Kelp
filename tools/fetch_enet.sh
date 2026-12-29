#!/bin/bash
# Fetches the ENet variant that clients of this protocol speak, into DIR/vendor/enet.
# It is ENet by Lee Salzman (MIT) at eb89a34 with the new packet header, from a public
# fork. Git verifies the content by the commit ID. All changes of the fork to the C code
# were read, see docs/engineering/DEPENDENCY_MATRIX.md.
set -euo pipefail
commit=3783e9df9aa0cc4762f6506f3152baa0b510961a
here=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-$here/target/enet}
[[ $out == /* ]] || out=$PWD/$out
if [[ -e $out/vendor/enet ]]; then
    [[ $(cat "$out/vendor/enet/.commit" 2>/dev/null) == "$commit" ]] && exit 0
    echo "$out/vendor/enet is something else, move it away" >&2
    exit 1
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git init -q "$work/enet"
cd "$work/enet"
git -c protocol.version=2 fetch -q --depth 1 https://github.com/eikarna/enet.git "$commit"
git -c advice.detachedHead=false checkout -q FETCH_HEAD
[[ $(git rev-parse HEAD) == "$commit" ]]
git apply --check "$here/native/enet.patch"
git apply "$here/native/enet.patch"
rm -rf .git
echo "$commit" > .commit
cd /
mkdir -p "$out/vendor"
mv "$work/enet" "$out/vendor/enet"
echo "ENet is in $out/vendor/enet"
