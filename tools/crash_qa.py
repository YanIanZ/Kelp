"""Failures of the server and its network helper, on macOS and Linux.

Usage: crash_qa.py SERVER TRANSPORT_DIRECTORY
"""
import json
import os
from pathlib import Path
import secrets
import select
import signal
import socket
import subprocess
import sys
import tempfile
import time

from listener_qa import request, require
from world_qa import DIRT, FIST, Player, ground


def start(binary, root, host, env):
    process = subprocess.Popen([binary, "loopback", root, host], env=env, text=True,
                               stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    require(select.select([process.stdout], [], [], 30)[0], "startup timeout")
    line = process.stdout.readline()
    return process, str(json.loads(line)["port"]) if line else None


def gone(pid, seconds=5):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        state = subprocess.run(["ps", "-o", "stat=", "-p", str(pid)], capture_output=True, text=True)
        if not state.stdout.strip() or state.stdout.strip().startswith("Z"):
            return True
        time.sleep(0.05)
    return False


def helper_of(server):
    found = subprocess.check_output(["pgrep", "-P", str(server.pid)], text=True).split()
    require(len(found) == 1, "one helper")
    return int(found[0])


def main(binary, transport):
    host = transport / "enet_host"
    password = secrets.token_urlsafe(24).encode()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(secrets.token_bytes(4096))
        env = {"PATH": "/usr/bin:/bin", "KELP_QA_ITEMS": str(catalog)}
        server, port = start(binary, root, host, env)
        require(request(root, 1, password, b"Digger") == 1, "registration")

        def play(port):
            token = request(root, 2, password, b"Digger")
            player = Player(transport / "enet_pipe", port, "Digger", token)
            player.join("HARBOR")
            return player

        player = play(port)
        spot = ground(player)
        player.edits(FIST, *spot, True)
        # Nonsense from somebody without a connection, large and small. The player goes on
        # meanwhile, and others can log in afterwards.
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as stranger:
            for n in range(20_000):
                stranger.sendto(os.urandom(1 + n * 37 % 1400), ("127.0.0.1", int(port)))
                if n % 4_000 == 0:
                    player.edits((DIRT, FIST)[n // 4_000 % 2], *spot, True)
        player.edits(FIST, *spot, True) if player.tiles[-1][2] else None
        time.sleep(1.1)
        require(request(root, 1, password, b"Late") == 1, "registration after a flood")
        late = Player(transport / "enet_pipe", port, "Late", request(root, 2, password, b"Late"))
        late.join("KELP")
        late.quit()
        # The helper stands still for some seconds, as on a machine that is far too busy.
        # Players go on afterwards.
        helper = helper_of(server)
        os.kill(helper, signal.SIGSTOP)
        time.sleep(6)
        os.kill(helper, signal.SIGCONT)
        time.sleep(1)
        require(server.poll() is None, "a pause of the helper ended the server")
        player = play(port)
        # The helper dies, as after an attack that the sandbox stopped. The server ends
        # with an error, so that a service manager starts it again.
        helper = helper_of(server)
        os.kill(helper, signal.SIGKILL)
        require(server.wait(timeout=10) != 0, "server went on without its helper")
        require(gone(helper), "helper left behind")

        def still_dug(player):
            return player.map[spot[1] * player.width + spot[0]] == 0

        server, port = start(binary, root, host, env)
        player = play(port)
        require(still_dug(player), "edit lost with the helper")
        # The server dies. Its helper must not keep the port or run on alone.
        helper = helper_of(server)
        server.kill()
        server.wait()
        require(gone(helper), "helper outlived the server")
        require((root / "control.sock").exists(), "nothing to recover from")
        # A service manager stops with SIGTERM.
        server, port = start(binary, root, host, env)
        player = play(port)
        require(still_dug(player), "edit lost with the server")
        helper = helper_of(server)
        server.terminate()
        require(server.wait(timeout=10) == 0, "SIGTERM is not a clean stop")
        require(gone(helper) and not (root / "control.sock").exists(), "leftovers after SIGTERM")
        text = subprocess.check_output(
            [binary, "dev", "ledger-inspect", "--in", root / "database/kelp.redb"], text=True)
        require("reconciled" in text, "ledger")
        # Something that answers like a helper, but is not confined like one.
        fake = root.parent / "fake"
        fake.write_text("#!/bin/sh\nprintf '\\020\\047'\nexec sleep 30\n")
        fake.chmod(0o700)
        server, port = start(binary, root, fake, env)
        require(port is None and server.wait(timeout=10) != 0, "unconfined helper accepted")
    print("Flood, a paused helper, helper killed, server killed, SIGTERM and an unconfined helper: handled, nothing lost.")


if __name__ == "__main__":
    require(len(sys.argv) == 3, __doc__)
    main(*(Path(p).resolve() for p in sys.argv[1:]))
