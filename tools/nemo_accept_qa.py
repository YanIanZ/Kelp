"""Acceptance cases N1 to N5 of docs/reports/NEMO_REQUESTS.md with the real Nemo.

Usage: nemo_accept_qa.py KELP_SERVER TRANSPORT NEMO [--late]

Browsers are HTTPS clients that forget cookies when they expire. Players are real UDP
clients. --late adds the cases that need 16 minutes. Everything is synthetic and local.
"""
from contextlib import closing
from http.client import HTTPSConnection
import json
import os
from pathlib import Path
import re
import secrets
import select
import signal
import ssl
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlencode

from listener_qa import require
from world_qa import Player

LATE = 16 * 60


def start(argv, env):
    child = subprocess.Popen(argv, env=env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    require(select.select([child.stdout], [], [], 10)[0], "startup")
    return child, json.loads(child.stdout.readline())


def stop(child):
    child.send_signal(signal.SIGINT)
    child.wait(timeout=10)


class Browser:
    def __init__(self, port, context):
        self.port, self.context, self.jar, self.login_id = port, context, {}, None

    def send(self, method, path, body=None):
        now = time.monotonic()
        self.jar = {k: v for k, v in self.jar.items() if v[1] > now}
        headers = {"Origin": f"https://localhost:{self.port}",
                   "Content-Type": "application/x-www-form-urlencoded",
                   "Cookie": "; ".join(f"{k}={v[0]}" for k, v in self.jar.items())}
        with closing(HTTPSConnection("localhost", self.port, context=self.context, timeout=20)) as c:
            c.request(method, path, body, headers)
            r = c.getresponse()
            page = r.read()
            for cookie in r.headers.get_all("Set-Cookie", []):
                name, value = cookie.split(";")[0].split("=", 1)
                age = re.search(r"Max-Age=(\d+)", cookie)
                self.jar[name] = (value, now + int(age[1]) if age else float("inf"))
            self.login_id = r.headers.get("nemo-logout-id", self.login_id)
            return r.status, page

    def form(self):
        status, page = self.send("GET", "/player/login/dashboard")
        require(status == 200, f"dashboard {status}")
        found = re.search(rb'name="_token" value="([A-Za-z0-9]+)"', page)
        return found[1].decode() if found else self.jar["__Host-nemo_form"][0]

    def login(self, name, password, new=False):
        fields = {"growId": name, "password": password, "_token": self.form(),
                  "type": "reg" if new else "log"}
        status, page = self.send("POST", "/player/growid/login/validate", urlencode(fields))
        require(status == 200, f"login {status} {page[:120]}")
        return json.loads(page)["token"].encode()

    def logout(self):
        body = f"_token={self.jar['__Host-nemo_form'][0]}"
        if self.login_id:
            body += f"&_login={self.login_id}"
        return self.send("POST", "/player/logout", body)[0]

    def refresh(self):
        page = self.send("POST", "/player/growid/validate/checktoken", "")[1]
        return json.loads(page)


def main(kelp, transport, nemo, late):
    env = {k: v for k, v in os.environ.items() if not k.startswith("KELP_")}
    password = secrets.token_urlsafe(24)
    with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
        tmp = Path(tmp).resolve()
        cert, key = tmp / "cert.pem", tmp / "key.pem"
        subprocess.run(["openssl", "req", "-x509", "-nodes", "-days", "1", "-newkey", "rsa:2048",
                        "-subj", "/CN=localhost", "-addext", "subjectAltName=DNS:localhost",
                        "-keyout", key, "-out", cert], check=True, stderr=subprocess.PIPE)
        key.chmod(0o600)
        items = tmp / "items.dat"
        items.write_bytes(secrets.token_bytes(4096))
        accounts = tmp / "accounts"
        subprocess.run([kelp, "init-accounts", accounts], check=True, env=env)
        env.update(KELP_QA_ITEMS=str(items), KELP_QA_PORT="0")
        game = [kelp, "loopback", accounts, transport / "enet_host"]
        server, ready = start(game, env)
        # Nemo is told a fixed address, so a restarted Kelp has to keep its port.
        env["KELP_QA_PORT"] = str(ready["port"])
        config = tmp / "nemo.json"
        config.write_text(json.dumps({
            "listen": "127.0.0.1:0", "game": f"127.0.0.1:{ready['port']}", "login_host": "localhost",
            "certificate": str(cert), "private_key": str(key),
            "control_socket": str(accounts / "control.sock")}))
        gate, status = start([nemo, config], env)
        context = ssl.create_default_context(cafile=str(cert))
        port = int(status["listen"].split(":")[-1])
        browser = lambda: Browser(port, context)
        life = LATE + 600

        def play(name, ticket):
            player = Player(transport / "enet_pipe", str(ready["port"]), name, ticket, life)
            player.join("KELP")
            return player

        def ended(player, seconds=5):
            deadline = time.monotonic() + seconds
            while not player.closed and time.monotonic() < deadline:
                player.read(0.2)
            return player.closed

        results = {}
        try:
            first, second = browser(), browser()
            play("Keeper", first.login("Keeper", password, new=True)).quit()
            time.sleep(1.2)
            # N2: the logout of an earlier browser does not reach the newer session.
            player = play("Keeper", second.login("Keeper", password))
            time.sleep(1.2)
            code = first.logout()
            results["N2"] = not ended(player, 2) and code in (204, 401)
            # N4: twice is as good as once.
            codes = (second.logout(), second.logout())
            results["N4"] = ended(player) and codes[0] == 204 and codes[1] in (204, 401, 403)
            time.sleep(1.2)
            # N3: nobody can confirm a logout while the game is down.
            player = play("Keeper", second.login("Keeper", password))
            stop(server)
            failed = second.logout()
            server, _ = start(game, env)
            again = second.logout()
            results["N3"] = failed >= 500 and again in (204, 401)
            time.sleep(1.2)
            if late:
                player = play("Keeper", second.login("Keeper", password))
                begin = asked = time.monotonic()
                while time.monotonic() - begin < LATE:
                    player.read(1)
                    require(not player.closed, "the game ended by itself")
                    player.lines = player.lines[-5:]
                    # Once, not after every answer. Kelp ends sessions that flood it.
                    if time.monotonic() - asked >= 20:
                        asked = time.monotonic()
                        player.text("action|input\n|text|/help")
                # N5: too late for a new ticket. N1: not too late to end the game.
                results["N5"] = second.refresh().get("status") == "error"
                code = second.logout()
                results["N1"] = code == 204 and ended(player)
        finally:
            for child in (gate, server):
                if child.poll() is None:
                    stop(child)
        for name, passed in sorted(results.items()):
            print(name, "passed" if passed else "FAILED")
        require(all(results.values()), "not accepted")


if __name__ == "__main__":
    require(len(sys.argv) in (4, 5), __doc__)
    main(*(Path(p).resolve() for p in sys.argv[1:4]), sys.argv[4:] == ["--late"])
