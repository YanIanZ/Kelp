#!/bin/bash
set -eu
src=$(cd "$1/vendor/enet" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cc -I"$src/include" -DHAS_POLL -DHAS_FCNTL -DHAS_INET_PTON -DHAS_INET_NTOP \
 -DHAS_MSGHDR_FLAGS -DHAS_SOCKLEN_T -DHAS_GETADDRINFO -DHAS_GETNAMEINFO \
 tools/enet_loop.c "$src"/{callbacks,compress,host,list,packet,peer,protocol,unix}.c -o "$tmp/check"
(cd "$tmp" && ./check)
KELP_FIXTURES="$tmp" cargo test --locked --test loopback -- --ignored
