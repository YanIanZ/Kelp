"""Players on another machine, simulated with two network namespaces on Linux.

Usage, as root on a disposable machine or container: tunnel_qa.py SERVER TRANSPORT USER

A plain link connects both. WireGuard runs on top of it. Kelp and the clients run as USER.
Nothing outside the two namespaces is touched.
"""
import ctypes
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
import threading
import time

from listener_qa import request, require
from world_qa import DIRT, FIST, Player, ground

PORT = "17091"
OUTER, INNER = "192.0.2.1", "10.77.0.1"


def sh(line, **kw):
    return subprocess.run(line, shell=True, check=True, text=True, capture_output=True, **kw).stdout.strip()


def network():
    for name, outer, inner in (("server", OUTER, INNER), ("player", "192.0.2.2", "10.77.0.2")):
        sh(f"ip netns add {name}; ip -n {name} link set lo up")
    sh("ip link add plain0 netns server type veth peer name plain0 netns player")
    keys = {}
    for name, outer, inner in (("server", OUTER, INNER), ("player", "192.0.2.2", "10.77.0.2")):
        sh(f"ip -n {name} addr add {outer}/24 dev plain0; ip -n {name} link set plain0 up")
        private = sh("wg genkey")
        keys[name] = (private, sh("wg pubkey", input=private))
        sh(f"ip -n {name} link add wgkelp type wireguard")
        sh(f"ip netns exec {name} wg set wgkelp listen-port 51820 private-key /dev/stdin", input=private)
        sh(f"ip -n {name} addr add {inner}/24 dev wgkelp; ip -n {name} link set wgkelp up")
    for name, other, outer, inner in (("server", "player", "192.0.2.2", "10.77.0.2"),
                                      ("player", "server", OUTER, INNER)):
        sh(f"ip netns exec {name} wg set wgkelp peer '{keys[other][1]}' "
           f"allowed-ips {inner}/32 endpoint {outer}:51820")


class Capture(threading.Thread):
    """Everything that crosses an interface of the player's namespace."""

    def __init__(self, device):
        super().__init__(daemon=True)
        self.data, self.on, ready = [], True, threading.Event()
        self.device, self.ready = device, ready
        self.start()
        ready.wait(5)

    def run(self):
        with open("/run/netns/player") as namespace:
            # Only this thread. Python has a function for it since 3.12.
            require(ctypes.CDLL(None).setns(namespace.fileno(), 0x40000000) == 0, "setns")
        with socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(3)) as raw:
            raw.bind((self.device, 0))
            raw.settimeout(0.2)
            self.ready.set()
            while self.on:
                try:
                    self.data.append(raw.recv(65535))
                except TimeoutError:
                    pass

    def stop(self):
        self.on = False
        self.join(5)
        return self.data


def main(binary, transport, user):
    network()
    within = lambda name: ("ip", "netns", "exec", name, "setpriv", f"--reuid={user}", f"--regid={user}",
                           "--clear-groups")
    password = secrets.token_urlsafe(24).encode()
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run(["chown", user, tmp], check=True)
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([*within("server"), binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(secrets.token_bytes(4096))
        catalog.chmod(0o644)

        def start(**settings):
            env = {"PATH": "/usr/sbin:/usr/bin:/sbin:/bin", "KELP_QA_ITEMS": str(catalog), **settings}
            server = subprocess.Popen([*within("server"), binary, "loopback", root, transport / "enet_host"],
                                      env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            require(select.select([server.stdout], [], [], 10)[0], "startup timeout")
            line = server.stdout.readline()
            return server, json.loads(line) if line else None

        def refused(why, **settings):
            server, ready = start(**settings)
            errors = server.communicate(timeout=10)[1]
            require(ready is None and server.returncode != 0 and why in errors, f"{settings}: {errors[-300:]}")

        # Nothing opens a port to others without a real tunnel.
        refused("WireGuard", KELP_LISTEN=f"{OUTER}:{PORT}")
        refused("one interface", KELP_LISTEN=f"0.0.0.0:{PORT}", KELP_TUNNEL="wgkelp")
        refused("not a WireGuard interface", KELP_LISTEN=f"{OUTER}:{PORT}", KELP_TUNNEL="plain0")
        refused("no interface", KELP_LISTEN=f"{INNER}:{PORT}", KELP_TUNNEL="wgnone")
        refused("does not belong", KELP_LISTEN=f"{OUTER}:{PORT}", KELP_TUNNEL="wgkelp")

        server, ready = start(KELP_LISTEN=f"{INNER}:{PORT}", KELP_TUNNEL="wgkelp",
                              KELP_CONNECTIONS_PER_ADDRESS="3")
        require(ready and ready["address"] == INNER, "tunnel refused")
        for name in (b"Alpha", b"Bravo", b"Charlie", b"Delta"):
            require(request(root, 1, password, name) == 1, "registration")

        def play(name):
            token = request(root, 2, password, name.encode())
            return token, Player(transport / "enet_pipe", PORT, name, token, 60, within("player"), (INNER,))

        outside, inside = Capture("plain0"), Capture("wgkelp")
        token, alpha = play("Alpha")
        alpha.join("HARBOR")
        spot = ground(alpha)
        alpha.edits(FIST, *spot, True)
        alpha.edits(DIRT, *spot, True)
        others = [play(n)[1] for n in ("Bravo", "Charlie")]
        # The fourth connection of this address is one too many. Players inside stay.
        try:
            play("Delta")
        except (RuntimeError, BrokenPipeError):
            pass
        else:
            raise RuntimeError("limit for one address")
        alpha.edits(FIST, *spot, True)
        plain, tunneled = b"".join(outside.stop()), b"".join(inside.stop())
        # ENet compresses, but the packet with the ticket is short and starts alike. So
        # compare what both captures have in common instead of looking for words.
        require(len(tunneled) > 10_000 and len(plain) > 10_000, "nothing captured")
        pieces = [tunneled[i:i + 24] for i in range(0, len(tunneled) - 24, 97)]
        seen = sum(piece in plain for piece in pieces if len(set(piece)) > 12)
        require(seen == 0, f"{seen} pieces of the game are readable outside the tunnel")
        require(b"HARBOR" not in plain and token not in plain, "readable outside the tunnel")

        for p in (alpha, *others):
            p.quit()
        # The same address, but around the tunnel over the plain link.
        sh(f"ip -n player route replace {INNER}/32 via {OUTER} dev plain0")
        try:
            Player(transport / "enet_pipe", PORT, "Around", b"x", 60, within("player"), (INNER,))
        except RuntimeError as error:
            require("hello" in str(error), str(error))
        else:
            raise RuntimeError("the game answers outside the tunnel")
        sh(f"ip -n player route del {INNER}/32 via {OUTER} dev plain0")
        # Through the tunnel it still works, and the edit is there.
        alpha = play("Alpha")[1]
        alpha.join("HARBOR")
        require(alpha.map[spot[1] * alpha.width + spot[0]] == 0, "edit")
        alpha.quit()
        server.send_signal(signal.SIGTERM)
        errors = server.communicate(timeout=10)[1]
        require(server.returncode == 0 and '"network":"tunnel","refused":1' in errors, errors[-300:])
    print("Tunnel: play works, nothing is readable outside, and no way around it.")


if __name__ == "__main__":
    require(len(sys.argv) == 4 and os.getuid() == 0, __doc__)
    try:
        main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), sys.argv[3])
    finally:
        for name in ("server", "player"):
            subprocess.run(["ip", "netns", "del", name], capture_output=True)
