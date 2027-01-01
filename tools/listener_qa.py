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
def listener(binary, root, host, env=None, crash=False, errors=None):
    """Stops with SIGINT, or with SIGKILL and no chance to save if `crash`. `errors` keeps stderr."""
    with subprocess.Popen([binary, "loopback", root, host],
                          stdout=subprocess.PIPE, stderr=errors, env=env) as process:
        try:
            require(select.select([process.stdout], [], [], 30)[0], "startup timeout")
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
    # The next start has to cope with what a crash leaves behind.
    require(crash == (root / "control.sock").exists(), "stale socket")


def concurrent_movement(client, port, tokens, *, sustained=False, paced=False, wait=None):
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
            require(process.wait(timeout=wait or (16 if sustained else 6)) == 0,
                    "concurrent movement failed")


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


def audit(binary, ledger):
    return subprocess.check_output([binary, "dev", "ledger-inspect", "--in", ledger], text=True)


def move(binary, root, host, env):
    """Takes over the files of an older server, first only as a trial. Some of these servers
    had a log, later ones a database already and only the accounts in files."""
    refused = subprocess.run([binary, "loopback", root, host], env=env, timeout=15,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    require(refused.returncode != 0 and b"ledger-migrate" in refused.stderr, "started with old files")
    (root / "control.sock").unlink(missing_ok=True)
    database = root / "database/kelp.redb"
    has_log = (root / "ledger.wal").exists()
    command = [binary, "dev", "ledger-migrate", "--root", root]
    tried = subprocess.check_output(command, text=True)
    require(not has_log or "85 gems" in tried, "the trial shows another ledger")
    require("accounts 2, checkpoints 1, dialog styles 1, kept logins 1" in tried,
            f"the trial shows something else: {tried}")
    require(database.exists() != has_log, "the trial changed something")
    subprocess.run([*command, "--apply"], check=True, stdout=subprocess.DEVNULL)
    require(database.exists(), "nothing was moved")


def refuses_downgrade(old, root, host, env):
    """An older server must neither start nor change anything once the ledger was moved."""
    log = root / "database/kelp.redb"
    before = log.read_bytes()
    result = subprocess.run([old, "loopback", root, host], env=env, timeout=15,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    require(result.returncode != 0, "older server started beside the database")
    # Any other startup failure would prove nothing about the format.
    known = (b"ledger has format", b"invalid private Kelp account store")
    require(any(reason in result.stderr for reason in known),
            f"unexpected refusal: {result.stderr[-300:]!r}")
    require(log.read_bytes() == before, "older server changed the database")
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
        env = dict(os.environ, KELP_QA_ITEMS=str(catalog), KELP_QA_EXPECT_NAME="LocalTester",
                   KELP_QA_REMEMBER_DAYS="30")
        with listener(binary, root, host, env, crash=True) as port:
            # Disconnect at the first menu, before requesting items or joining a world.
            ticket, refresh = control_v1(root, 3, password, b"LocalTester")
            subprocess.run([client, port, "logon"], input=ticket, env=env, check=True, timeout=7)
            token, browser = control_v1(root, 4, refresh)
            impaired_world(client, port, token, dict(env, KELP_QA_CREATE_WORLD="1"))
        # The session's changes exist only in the journal at this point.
        log = root / "ledger.wal"
        kept = log.read_bytes() if log.exists() else None
        report = audit(binary, root / "database/kelp.redb" if kept is None else log)
        # Older builds have another word for the same money.
        left = "85 credits" if kept else "85 gems"
        require("reconciled" in report and left in report, f"ledger after SIGKILL: {report}")
        # Servers that have everything in the database only hand it over.
        marks = (Path(tmp).resolve() / "fresh")
        subprocess.run([newest, "init-accounts", marks], check=True)
        mark = ".kelp-accounts"
        moves = older and (root / mark).read_bytes() != (marks / mark).read_bytes()
        if moves:
            move(newest, root, host, env)
        with listener(newest, root, host, env) as port:
            # The browser is still logged in, although the server was killed.
            token, _ = control_v1(root, 4, browser)
            subprocess.run([client, port, "world"], input=token, check=True, timeout=22,
                           env=dict(env, KELP_QA_CREATE_WORLD="1", KELP_QA_RESTORE="1",
                                    KELP_QA_SILENT="1"))
        database = root / "database/kelp.redb"
        require("reconciled" in audit(newest, database), "final ledger")
        if older and not moves:
            print("Took over the database of an older server.")
        if moves:
            refuses_downgrade(binary, root, host, env)
            with listener(newest, root, host, env):
                pass
            require("reconciled" in audit(newest, database), "ledger after refusal")
            require(kept is None or log.read_bytes() == kept, "the old log was changed")
            print("Moved the files of an older server, which then refused to start.")
        print("Purchases and dug block recovered after SIGKILL.")
    print("Store tabs, receipts, dialog preview, save and theme restore passed.")
    print("Store purchase, replay rejection, balance and grant after restart passed.")
    print("Wrench inspection, harvest, inventory restore, placement and checkpoint respawn passed.")
    print("GrowID before world selection, categories, invalid names, green owned world, catalog, map, movement and re-entry passed.")
    print("Fresh registration, login, concurrent ENet movement, rejection, restart and shutdown passed.")


if __name__ == "__main__":
    run(Path(sys.argv[1] if len(sys.argv) > 1 else "target/transport").resolve())
