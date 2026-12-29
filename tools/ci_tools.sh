#!/bin/bash
# Fetches the checkers used in CI on Linux x86-64 into DIR. The digests are pinned, so a
# release that was replaced later is refused.
set -euo pipefail
out=${1:?directory}
mkdir -p "$out"
fetch() {
    local file=$out/${1##*/}
    curl -sSfL --retry 3 -o "$file" "https://github.com/$1"
    echo "$2  $file" | sha256sum -c -
    tar -xzf "$file" -C "$out" "${@:3}"
    rm "$file"
}
fetch EmbarkStudios/cargo-deny/releases/download/0.22.3/cargo-deny-0.22.3-x86_64-unknown-linux-musl.tar.gz \
    f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c --strip-components=1
fetch gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_linux_x64.tar.gz \
    551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb gitleaks
fetch rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz \
    8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8 actionlint
