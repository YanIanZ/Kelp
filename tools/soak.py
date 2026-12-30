"""Players on a private loopback server for hours: memory, ledger size and sessions.

Usage: soak.py SERVER TRANSPORT MINUTES

One player stays connected all the time, longer than a login lasts. Another leaves and
logs in again, a third changes worlds. Uses synthetic accounts in a temporary
directory. Shows leaks and growth, not how many players a server can hold.
"""
from pathlib import Path
import secrets
import signal
import subprocess
import sys
import tempfile
import time

from listener_qa import listener, request, require
from world_qa import DIRT, FIST, Player, ground


def usage(pid):
    out = subprocess.check_output(["ps", "-o", "rss=,time=", "-p", str(pid)], text=True)
    rss, cpu = out.split()
    return int(rss) / 1024, cpu


def server_of(root):
    found = subprocess.check_output(["pgrep", "-f", f"loopback {root}"], text=True).split()
    require(len(found) == 1, "server process")
    return int(found[0])


def main(binary, transport, minutes):
    password = secrets.token_urlsafe(24).encode()
    life = str(int(minutes * 60) + 600)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([binary, "init-accounts", root], check=True)
        catalog = root.parent / "synthetic.bin"
        catalog.write_bytes(secrets.token_bytes(4096))
        env = {"PATH": "/usr/bin:/bin", "KELP_QA_ITEMS": str(catalog), "KELP_QA_SOCIAL": "toolkit",
               "KELP_METRICS": "1"}

        def connect(port, name):
            token = request(root, 2, password, name.encode())
            return Player(transport / "enet_pipe", port, name, token, life)

        with listener(binary, root, transport / "enet_host", env) as port:
            for name in ("Stayer", "Returner", "Traveler"):
                require(request(root, 1, password, name.encode()) == 1, "registration")
            stayer, returner, traveler = (connect(port, n)
                                          for n in ("Stayer", "Returner", "Traveler"))
            stayer.join("HARBOR")
            returner.join("KELP")
            traveler.join("REEF")
            spot = ground(stayer)
            stayer.edits(FIST, *spot, True)
            pid, begin = server_of(root), time.monotonic()
            rounds = edits = logins = travels = 0
            largest, report = 0, 0.0
            while (elapsed := time.monotonic() - begin) < minutes * 60:
                if elapsed >= report:
                    memory, cpu = usage(pid)
                    log = (root / "database/kelp.redb").stat().st_size
                    print(f"{elapsed / 60:6.1f} min  {memory:6.1f} MiB  cpu {cpu}  "
                          f"log {log / 1024:.0f} KiB  edits {edits}  logins {logins}", flush=True)
                    report += max(60.0, minutes * 60 / 24)
                stayer.edits(DIRT, *spot, True)
                stayer.edits(FIST, *spot, True)
                edits += 2
                largest = max(largest, (root / "database/kelp.redb").stat().st_size)
                rounds += 1
                # Keeps lists of received packets from growing in this script.
                for p in (stayer, returner, traveler):
                    p.drain()
                    p.lines, p.panels, p.tiles = p.lines[-20:], p.panels[-5:], p.tiles[-20:]
                if rounds % 20 == 0:
                    stayer.ask("/world info", "belongs to Stayer", panel=True)
                    traveler.leave()
                    traveler.join(("REEF", "KELP")[travels % 2])
                    travels += 1
                if rounds % 60 == 0:
                    returner.quit()
                    time.sleep(0.5)
                    returner = connect(port, "Returner")
                    returner.join("KELP")
                    logins += 1
            require(not stayer.closed, "the long session ended")
            memory, cpu = usage(pid)
            print(f"end: {memory:.1f} MiB, cpu {cpu}, {edits} edits, {travels} changes of world, "
                  f"{logins} logins, largest log {largest / 1024:.0f} KiB", flush=True)
            for p in (stayer, returner, traveler):
                p.quit()
        text = subprocess.check_output(
            [binary, "dev", "ledger-inspect", "--in", root / "database/kelp.redb"], text=True)
        require("reconciled" in text, "ledger")
        t = time.monotonic()
        with listener(binary, root, transport / "enet_host", env) as port:
            print(f"restart took {time.monotonic() - t:.2f} s, ledger adds up")
            again = connect(port, "Stayer")
            again.join("HARBOR")
            require(again.map[spot[1] * again.width + spot[0]] == 0, "last edit")
            again.quit()


if __name__ == "__main__":
    require(len(sys.argv) == 4, __doc__)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), float(sys.argv[3]))
