"""Compiles tools/sandbox_probe.c and checks the Linux sandbox on this kernel."""
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ATTEMPTS = ["open", "create", "stat", "unlink", "socket", "unix-socket", "connect", "fork", "exec",
            "kill", "ptrace", "memory-of-parent", "executable-map", "executable-protect",
            "read-other", "write-other", "dup", "limits", "unshare", "io-uring", "bpf", "prctl",
            "setuid", "capset", "mount", "thread"]


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def status(pid):
    lines = Path(f"/proc/{pid}/status").read_text().splitlines()
    return dict(line.split(":\t", 1) for line in lines if ":\t" in line)


def main():
    require(sys.platform == "linux", "Linux only")
    require(os.getuid() != 0, "run as an ordinary user")
    with tempfile.TemporaryDirectory() as tmp:
        probe = Path(tmp) / "probe"
        subprocess.run([os.environ.get("CC", "cc"), "-std=gnu11", "-O2", "-Wall", "-Wextra", "-Werror", "-Wno-unused-result", "-Wno-nonnull",
                        HERE / "sandbox_probe.c", "-o", probe], check=True)
        # A descriptor above the usual ones, which the helper must not keep.
        secret = os.open(__file__, os.O_RDONLY)
        os.dup2(secret, 9, inheritable=True)
        with subprocess.Popen([probe, "echo"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              close_fds=False) as child:
            port = int.from_bytes(child.stdout.read(2), "little")
            found = status(child.pid)
            require(found["Seccomp"] == "2" and found["NoNewPrivs"] == "1", "not confined")
            require(all(int(found[c], 16) == 0 for c in ("CapEff", "CapPrm", "CapInh", "CapAmb")),
                    "capabilities left")
            require(len(os.listdir(f"/proc/{child.pid}/fd")) == 5, "unexpected descriptors")
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as peer:
                peer.settimeout(5)
                for size in (1, 1200, 60_000):
                    data = os.urandom(size)
                    peer.sendto(data, ("127.0.0.1", port))
                    require(peer.recv(65536) == data, "echo")
            child.stdin.write(b"x")
            child.stdin.flush()
            require(child.stdout.read(1) == b"x", "pipes")
            child.stdin.close()
            require(child.wait(timeout=5) == 0, f"echo ended with {child.returncode}")
        require(subprocess.run([probe, "hoard"], timeout=5).returncode == 0, "memory is not limited")
        for name in ATTEMPTS:
            code = subprocess.run([probe, name], cwd=tmp, timeout=5).returncode
            require(code == -signal.SIGSYS, f"{name}: ended with {code}")
    print(f"Sandbox: network and pipes work, memory is limited, "
          f"{len(ATTEMPTS)} other things end the process.")


if __name__ == "__main__":
    main()
