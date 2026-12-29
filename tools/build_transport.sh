#!/bin/bash
set -eu
src=$(cd "$1/vendor/enet" && pwd)
out=${2:-target/transport}
mkdir -p "$out"
for entry in native/enet_host.c tools/enet_client.c tools/enet_pipe.c; do
    cc -std=gnu11 -O2 -I"$src/include" -DHAS_POLL -DHAS_FCNTL -DHAS_INET_PTON -DHAS_INET_NTOP \
       -DHAS_MSGHDR_FLAGS -DHAS_SOCKLEN_T -DHAS_GETADDRINFO -DHAS_GETNAMEINFO \
       "$entry" "$src"/{callbacks,compress,host,list,packet,peer,protocol,unix}.c -o "$out/$(basename "$entry" .c)"
done
