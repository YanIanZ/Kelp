"""Isolated QA client and server pair with explicit local endpoints.

  up     start a private Kelp and Nemo on free ports and write client.json
  probe  read discovery through a client.json, without logging in
  login  register a throwaway account and enter the game through a client.json

A client.json names every address, the expected server name and the certificate:

  {"login": "127.0.0.1:8443", "server_name": "localhost",
   "certificate": "/path/cert.pem", "game": "127.0.0.1:50000", "protocol": 230}

Nothing is resolved through DNS or /etc/hosts and no certificate is added to a
trust store. Only loopback addresses are accepted. `login` creates an account, so
it refuses servers that `up` did not start unless --allow-foreign is given.
"""
import argparse
from contextlib import contextmanager
from http.client import HTTPSConnection
import json
import os
from pathlib import Path
import re
import secrets
import select
import signal
import socket
import ssl
import subprocess
import tempfile
import time
from urllib.parse import urlencode

ROOT = Path(__file__).resolve().parent.parent
RUNNING = []
FIELDS = {"login", "server_name", "certificate", "game", "protocol"}


def endpoint(text):
    host, _, port = text.rpartition(":")
    if host != "127.0.0.1" or not port.isdigit() or not 0 < int(port) < 65536:
        raise SystemExit(f"{text!r} is not an address such as 127.0.0.1:8443")
    return host, int(port)


def load(path):
    data = json.loads(Path(path).read_text())
    if not FIELDS <= set(data) <= FIELDS | {"disposable"}:
        raise SystemExit(f"{path} must contain {', '.join(sorted(FIELDS))}")
    endpoint(data["login"])
    endpoint(data["game"])
    if data["protocol"] not in (228, 230):
        raise SystemExit("protocol must be 228 or 230")
    return data


class Direct(HTTPSConnection):
    """Connects to a fixed address while verifying another server name."""

    def __init__(self, client):
        self.target = endpoint(client["login"])
        context = ssl.create_default_context(cafile=client["certificate"])
        port = self.target[1]
        super().__init__(client["server_name"], port, context=context, timeout=30)
        self.tls = context

    def connect(self):
        plain = socket.create_connection(self.target, self.timeout)
        self.sock = self.tls.wrap_socket(plain, server_hostname=self.host)


def clean_environment(protocol):
    """Settings for another server must not leak in from the calling shell."""
    env = {k: v for k, v in os.environ.items() if not k.startswith(("KELP_", "ENET_"))}
    env["KELP_QA_PROTOCOL"] = str(protocol)
    return env


def request(client, method, path, body=None, headers=None):
    connection = Direct(client)
    try:
        connection.request(method, path, body, headers or {})
        response = connection.getresponse()
        return response.status, response.headers, response.read()
    finally:
        connection.close()


def probe(client):
    status, _, body = request(client, "POST", "/growtopia/server_data.php", b"")
    if status != 200:
        raise SystemExit(f"discovery answered {status}")
    lines = body.decode("ascii").splitlines()
    found = dict(line.split("|", 1) for line in lines if "|" in line)
    game = f"{found['server']}:{found['port']}"
    if game != client["game"]:
        raise SystemExit(f"discovery names {game}, expected {client['game']}")
    print(f"discovery passed: {client['server_name']} at {client['login']}, game {game}")


def login(client, transport):
    page = request(client, "GET", "/player/login/dashboard")
    token = re.search(rb'name="_token" value="([a-zA-Z0-9]+)"', page[2])
    if page[0] != 200 or not token:
        raise SystemExit("no login form")
    cookies = "; ".join(c.split(";")[0] for c in page[1].get_all("Set-Cookie") or [])
    form = {"type": "reg", "growId": "Qa" + secrets.token_hex(6),
            "password": secrets.token_urlsafe(24), "_token": token[1].decode()}
    headers = {"Cookie": cookies, "Content-Type": "application/x-www-form-urlencoded"}
    path = "/player/growid/login/validate"
    status, _, body = request(client, "POST", path, urlencode(form), headers)
    if status != 200:
        raise SystemExit(f"registration answered {status}")
    ticket = json.loads(body)["token"].encode()
    port = str(endpoint(client["game"])[1])
    enet = [transport / "enet_client", port]
    env = clean_environment(client["protocol"])
    subprocess.run(enet, input=ticket, check=True, timeout=15, env=env,
                   stdout=subprocess.DEVNULL)
    # A ticket works once.
    subprocess.run([*enet, "deny"], input=ticket, check=True, timeout=15, env=env,
                   stdout=subprocess.DEVNULL)
    print("login passed: registered, entered over UDP, second use refused")


@contextmanager
def service(argv, env):
    """Runs a server until the block ends and yields its ready event."""
    with subprocess.Popen(argv, env=env, stdout=subprocess.PIPE, start_new_session=True) as child:
        try:
            if not select.select([child.stdout], [], [], 15)[0]:
                raise TimeoutError(f"{argv[0]} did not start")
            ready = json.loads(child.stdout.readline())
            if ready.get("event") != "ready":
                raise RuntimeError(f"{argv[0]}: {ready}")
            RUNNING.append(child)
            yield ready
        finally:
            if child in RUNNING:
                RUNNING.remove(child)
            if child.poll() is None:
                child.send_signal(signal.SIGINT)
            try:
                child.communicate(timeout=15)
            except subprocess.TimeoutExpired:
                child.kill()
                raise


def watch():
    """Waits until a server ends by itself. The other one alone would only look alive."""
    while True:
        for child in RUNNING:
            if child.poll() is not None:
                raise SystemExit(f"{child.args[0]} ended with {child.returncode}, stopping the rest")
        time.sleep(1)


@contextmanager
def stack(root, server, transport, nemo):
    """Private accounts, certificate and ports below `root`."""
    env = clean_environment(230)
    cert, key, accounts = root / "cert.pem", root / "key.pem", root / "accounts"
    if not cert.exists():
        subprocess.run(["openssl", "req", "-x509", "-nodes", "-days", "7", "-newkey", "rsa:2048",
                        "-subj", "/CN=localhost", "-addext", "subjectAltName=DNS:localhost",
                        "-keyout", key, "-out", cert], check=True, stderr=subprocess.PIPE)
        key.chmod(0o600)
    if not accounts.exists():
        subprocess.run([server, "init-accounts", accounts], env=env, check=True)
    with service([server, "loopback", accounts, transport / "enet_host"], env) as game:
        config = root / "nemo.json"
        address = f"127.0.0.1:{game['port']}"
        config.write_text(json.dumps({
            "listen": "127.0.0.1:0", "game": address, "login_host": "localhost",
            "certificate": str(cert), "private_key": str(key),
            "control_socket": str(accounts / "control.sock")}))
        with service([nemo, config], env) as edge:
            client = {"login": edge["listen"], "server_name": "localhost",
                      "certificate": str(cert), "game": address, "protocol": 230,
                      "disposable": True}
            (root / "client.json").write_text(json.dumps(client, indent=2) + "\n")
            yield client


def target_directory():
    out = subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=ROOT)
    return Path(json.loads(out)["target_directory"])


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    up = commands.add_parser("up")
    up.add_argument("--nemo", type=Path, required=True, help="Nemo executable")
    up.add_argument("--root", type=Path, help="keep state in this directory")
    up.add_argument("--check", action="store_true", help="probe, log in and stop")
    for name in ["probe", "login"]:
        command = commands.add_parser(name)
        command.add_argument("config")
        if name == "login":
            command.add_argument("--allow-foreign", action="store_true")
    args = parser.parse_args()
    if args.command == "probe":
        return probe(load(args.config))
    target = target_directory()
    transport = target / "transport"
    if args.command == "login":
        client = load(args.config)
        if not client.get("disposable") and not args.allow_foreign:
            raise SystemExit("this server was not started by `up`, see --allow-foreign")
        return login(client, transport)
    # Unix socket paths are short, so the default must not be a long TMPDIR.
    with tempfile.TemporaryDirectory(prefix="kelp-qa-", dir="/private/tmp"
                                     if Path("/private/tmp").is_dir() else None) as temporary:
        root = (args.root or Path(temporary)).resolve()
        root.mkdir(mode=0o700, parents=True, exist_ok=True)
        server = target / "debug/kelp-server"
        with stack(root, server, transport, args.nemo.resolve()) as client:
            if args.check:
                probe(client)
                return login(client, transport)
            print(json.dumps(client, indent=2))
            print(f"wrote {root / 'client.json'}, press Ctrl-C to stop", flush=True)
            try:
                watch()
            except KeyboardInterrupt:
                pass


if __name__ == "__main__":
    main()
