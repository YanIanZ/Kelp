#!/bin/bash
# Independent negative test with disposable, same-UID files.
set -eu
cd "$(dirname "$0")/.."
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
dir=$(cd "$dir" && pwd -P)
mkdir "$dir/accounts"
echo synthetic > "$dir/accounts/record"
cat > "$dir/probe.c" <<'C'
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <stdio.h>
static int denied(int value) {
    return value == -1 && (errno == EPERM || errno == EACCES);
}
int main(int argc, char **argv) {
    if (argc != 3 || !denied(open(argv[1], O_RDONLY)) ||
        !denied(open(argv[1], O_WRONLY)) || !denied(fork())) return 1;
    struct sockaddr_un addr = {.sun_family = AF_UNIX};
    if (snprintf(addr.sun_path, sizeof addr.sun_path, "%s", argv[2]) >= sizeof addr.sun_path) return 2;
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    return fd < 0 || !denied(connect(fd, (void*)&addr, sizeof addr));
}
C
cc "$dir/probe.c" -o "$dir/probe"
python3 - "$dir" <<'PY'
import socket, subprocess, sys
from pathlib import Path
base = Path(sys.argv[1])
root = base / 'accounts'
host = base / 'probe'
with socket.socket(socket.AF_UNIX) as control:
    path = str(root / 'control.sock')
    control.bind(path)
    control.listen(1)
    subprocess.run(['/usr/bin/sandbox-exec', '-D', f'HOST={host}', '-D',
                    f'ACCOUNTS={root}', '-f', 'native/helper.sb', host,
                    root / 'record', path], check=True, timeout=5)
print("Denied account read/write, fork and control socket access")
PY
