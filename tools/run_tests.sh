#!/bin/bash
# Builds the Rust tests once and runs the binaries next to each other. Same tests as
# `cargo test`, in less time. Prints the output of a binary only if it fails.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
cargo test --locked --no-run --message-format=json 2>"$out/build.log" >"$out/build.json" ||
    { tail -60 "$out/build.log"; exit 1; }
python3 -c '
import json, sys
for line in open(sys.argv[1]):
    m = json.loads(line)
    if m.get("executable") and m["profile"]["test"]:
        print(m["executable"])' "$out/build.json" >"$out/list"
export out
# shellcheck disable=SC2016
xargs -P "${JOBS:-4}" -I{} bash -c '
    name=$(basename "$1")
    if "$1" >"$out/$name.log" 2>&1; then
        grep "^test result" "$out/$name.log" | sed "s/^/${name%-*}: /"
    else
        cat "$out/$name.log"; exit 1
    fi' _ {} <"$out/list" || { echo 'some tests failed'; exit 1; }
cargo test --locked --doc 2>&1 | grep '^test result'
