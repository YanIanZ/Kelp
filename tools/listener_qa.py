"""Exercise Kelp and the local ENet child from an independent client."""
from contextlib import ExitStack, contextmanager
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


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def request(root, op, password, name=b"LocalTester"):
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as stream:
        stream.settimeout(12)
        stream.connect(str(root / "control.sock"))
        stream.sendall(bytes([op, len(name), len(password)]) + name + password)
        header = stream.recv(1)
        require(header, "missing response")
        if op == 1 or header == bytes([0]):
            return header[0]
        token = stream.recv(header[0], socket.MSG_WAITALL)
        require(len(token) == header[0], "truncated ticket")
        return token


def control_v1(root, op, secret, name=b""):
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as stream:
        stream.settimeout(12)
        stream.connect(str(root / "control.sock"))
        stream.sendall(bytes([255, 1, op, len(name), len(secret)]) + name + secret)
        status = stream.recv(1)
        require(status, "missing control response")
        if status == bytes([0]) or op == 5:
            return status[0]

        def token(header):
            require(header and 1 <= header[0] <= 128, "bad token length")
            value = stream.recv(header[0], socket.MSG_WAITALL)
            require(len(value) == header[0], "short token")
            return value

        return token(status), token(stream.recv(1))


def check_logout(root, client, port, password):
    for header in (bytes([255, 2, 5]), bytes([255, 1, 5, 0, 129]), bytes([5, 0, 1])):
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as stream:
            stream.settimeout(3)
            stream.connect(str(root / "control.sock"))
            stream.sendall(header)
            require(stream.recv(1) == bytes([0]), "invalid control header accepted")
    name = b"LocalTester"
    _, refresh = control_v1(root, 3, password, name)
    pending, current = control_v1(root, 4, refresh)
    require(control_v1(root, 4, refresh) == 0, "refresh replay")
    require(control_v1(root, 5, current) == 1, "pending logout")
    require(control_v1(root, 4, current) == 0, "refresh after logout")
    require(control_v1(root, 5, current) == 0, "logout replay")
    subprocess.run([client, port, "deny"], input=pending, check=True, timeout=7)
    ticket, refresh = control_v1(root, 3, password, name)
    with subprocess.Popen([client, port, "logout"], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as active:
        active.stdin.write(ticket)
        active.stdin.close()
        require(active.stdout.readline() == b"spawned\n", "logout client did not spawn")
        require(control_v1(root, 5, refresh) == 1, "active logout")
        require(active.wait(timeout=6) == 0, "peer not disconnected")


@contextmanager
def listener(binary, root, host, env=None, crash=False):
    """Stops with SIGINT, or with SIGKILL and no chance to save if `crash`."""
    with subprocess.Popen([binary, "loopback", root, host],
                          stdout=subprocess.PIPE, env=env) as process:
        try:
            require(select.select([process.stdout], [], [], 10)[0], "startup timeout")
            status = json.loads(process.stdout.readline())
            require(status["event"] == "ready", "missing readiness")
            yield str(status["port"])
        finally:
            if process.poll() is None:
                process.send_signal(signal.SIGKILL if crash else signal.SIGINT)
            try:
                expected = -signal.SIGKILL if crash else 0
                require(process.wait(timeout=6) == expected, "unclean server shutdown")
            except subprocess.TimeoutExpired:
                process.kill()
                raise
    if crash:
        (root / "control.sock").unlink()
    require(not (root / "control.sock").exists(), "stale socket")


def concurrent_movement(client, port, tokens, *, sustained=False, paced=False):
    mode = "sustained" if sustained else "paired"
    with ExitStack() as stack:
        clients = [
            stack.enter_context(subprocess.Popen(
                [client, port, mode], stdin=subprocess.PIPE,
                stdout=subprocess.PIPE))
            for _ in tokens
        ]
        for process, token in zip(clients, tokens):
            require(isinstance(token, bytes), "missing concurrent ticket")
            process.stdin.write(bytes([len(token)]) + token)
            process.stdin.flush()
            if paced:
                # Stagger admissions. All clients still share the movement barrier.
                time.sleep(0.06)
        owners = []
        for process in clients:
            require(select.select([process.stdout], [], [], 5)[0], "spawn timeout")
            owner = process.stdout.read(4)
            require(len(owner) == 4, "missing spawned player")
            owners.append(owner)
        require(len(set(owners)) == len(clients), "shared player identity")
        for process in clients:
            process.stdin.write(bytes([1]))
            process.stdin.close()
        for process in clients:
            require(process.wait(timeout=16 if sustained else 6) == 0, "concurrent movement failed")


def impaired_world(client, port, token, env):
    """Single-client loopback relay. No capture files or external addresses."""
    server = ("127.0.0.1", int(port))
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as relay:
        relay.bind(("127.0.0.1", 0))
        relay.settimeout(0.05)
        endpoint = str(relay.getsockname()[1])
        with subprocess.Popen([client, endpoint, "world"], stdin=subprocess.PIPE, env=env) as child:
            child.stdin.write(token)
            child.stdin.close()
            deadline = time.monotonic() + 22
            peer = held = None
            fragments = duplicates = 0
            while child.poll() is None and time.monotonic() < deadline:
                try:
                    data, source = relay.recvfrom(65535)
                except socket.timeout:
                    continue
                if source == server:
                    require(peer is not None, "missing client")
                    if len(data) >= 1000:
                        fragments += 1
                        if fragments == 1:
                            continue
                        if fragments == 2:
                            held = data
                            continue
                    relay.sendto(data, peer)
                    if held is not None and fragments == 3:
                        relay.sendto(held, peer)
                        held = None
                elif source[0] == "127.0.0.1" and peer in (None, source):
                    peer = source
                    relay.sendto(data, server)
                    if fragments >= 4:
                        relay.sendto(data, server)
                        duplicates += 1
            if child.poll() is None:
                child.kill()
            require(child.wait() == 0, "impaired world transfer failed")
            require(fragments >= 4 and held is None and duplicates, "faults not exercised")


def audit(binary, root):
    return subprocess.check_output(
        [binary, "dev", "ledger-inspect", "--in", root / "ledger.wal"], text=True)


def refuses_downgrade(old, root, host, env):
    """An older server must neither open nor change a log in the newer format."""
    log = root / "ledger.wal"
    before = log.read_bytes()
    result = subprocess.run([old, "loopback", root, host], env=env, timeout=15,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    require(result.returncode != 0, "older server opened the upgraded log")
    # Any other startup failure would prove nothing about the format.
    require(b"KvVersionFloor" in result.stderr or b"unknown variant" in result.stderr,
            f"unexpected refusal: {result.stderr[-300:]!r}")
    require(log.read_bytes() == before, "older server changed the upgraded log")
    (root / "control.sock").unlink(missing_ok=True)


def run(transport):
    target = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"]))["target_directory"]
    newest = Path(target) / "debug/kelp-server"
    # Optionally let an older server write the data that this one takes over.
    older = os.environ.get("KELP_QA_UPGRADE_FROM")
    binary = Path(older).resolve() if older else newest
    host = transport / "enet_host"
    client = transport / "enet_client"
    password = secrets.token_urlsafe(24).encode()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "new"
        subprocess.run([binary, "init-accounts", root], check=True)
        with listener(binary, root, host) as port:
            require(request(root, 1, password) == 1, "registration")
            require(request(root, 1, password, b"localtester") == 0, "duplicate")
            require(request(root, 2, b"incorrect password") == 0, "password rejection")
            token = request(root, 2, password)
            require(isinstance(token, bytes), "missing token")
            subprocess.run([client, port, "deny"], input=b"invalid", check=True, timeout=7)
            subprocess.run([client, port], input=token, check=True, timeout=7)
            subprocess.run([client, port, "deny"], input=token, check=True, timeout=7)
            second = b"OtherTester"
            require(request(root, 1, password, second) == 1, "second registration")
            concurrent_movement(client, port, [
                request(root, 2, password),
                request(root, 2, password, second),
            ])
            check_logout(root, client, port, password)
            pending = request(root, 2, password)
        with listener(binary, root, host) as port:
            subprocess.run([client, port, "deny"], input=pending, check=True, timeout=7)
            token = request(root, 2, password, b"localtester")
            subprocess.run([client, port], input=token, check=True, timeout=7)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(secrets.token_bytes(128 * 1024))
        env = dict(os.environ, KELP_QA_ITEMS=str(catalog), KELP_QA_EXPECT_NAME="LocalTester")
        storage = os.environ.get("KELP_QA_STORAGE") == "toolkit"
        local = "KELP_PG_SOCKET" not in os.environ
        with listener(binary, root, host, env, crash=storage) as port:
            # Disconnect at the first menu, before requesting items or joining a world.
            ticket, refresh = control_v1(root, 3, password, b"LocalTester")
            subprocess.run([client, port, "logon"], input=ticket, env=env, check=True, timeout=7)
            token, _ = control_v1(root, 4, refresh)
            impaired_world(client, port, token, dict(env, KELP_QA_CREATE_WORLD="1"))
        if storage and local:
            # The session's changes exist only in the journal at this point.
            report = audit(binary, root)
            require("reconciled" in report and "85 credits" in report, "ledger after SIGKILL")
        with listener(newest, root, host, env) as port:
            token = request(root, 2, password)
            subprocess.run([client, port, "world"], input=token, check=True, timeout=22,
                           env=dict(env, KELP_QA_CREATE_WORLD="1", KELP_QA_RESTORE="1"))
        if storage and local:
            require("reconciled" in audit(newest, root), "final ledger")
            if older and os.environ.get("KELP_QA_DOWNGRADE") == "opens":
                with listener(binary, root, host, env):
                    pass
                require("reconciled" in audit(newest, root), "ledger after downgrade")
                print("Upgrade and downgrade after a clean stop passed.")
            elif older:
                refuses_downgrade(binary, root, host, env)
                with listener(newest, root, host, env):
                    pass
                require("reconciled" in audit(newest, root), "ledger after refusal")
                print("Upgrade from an older server passed, downgrade refused without changes.")
            print("Purchases and dug block recovered after SIGKILL.")
    print("Store tabs, receipts, dialog preview, save and theme restore passed.")
    print("Store purchase, replay rejection, balance and grant after restart passed.")
    print("Wrench inspection, harvest, inventory restore, placement and checkpoint respawn passed.")
    print("GrowID before world selection, categories, invalid names, green owned world, catalog, map, movement and re-entry passed.")
    print("Fresh registration, login, concurrent ENet movement, rejection, restart and shutdown passed.")


if __name__ == "__main__":
    run(Path(sys.argv[1] if len(sys.argv) > 1 else "target/transport").resolve())
