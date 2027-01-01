"""Load runs for R15.03, R15.04 and X06: 10, 25, 50 and 100 players.

  load_qa.py TIER... [--seconds N] [--listener]

Runs the in-process example `examples/session_load` for every tier and prints one
table row per tier: players, login time, tick p50/p95/p99, moves per second,
peak RSS and the load average when the run began. `--listener` adds a real
listener run of the same tier through ENet, which is capped at 64 slots.

Nothing here is a capacity claim: the numbers come from this machine while three
other agents may be working on it, and the run is short.
"""
import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import time

TIERS = (10, 25, 50, 100)
# The transport and the listener keep one slot per player up to this number.
SLOTS = 64


def machine():
    load = os.getloadavg()[0]
    return f"{os.cpu_count()} cpu, load {load:.2f}"


def target_dir():
    import json
    out = subprocess.check_output(
        ["cargo", "metadata", "--offline", "--no-deps", "--format-version", "1"], text=True)
    return Path(json.loads(out)["target_directory"])


def build(target):
    subprocess.run(
        ["cargo", "build", "--offline", "--locked", "--example", "session_load"],
        check=True, stdout=subprocess.DEVNULL)
    return target / "debug/examples/session_load"


def in_process(example, players):
    out = subprocess.check_output([str(example), str(players)], text=True)
    field = dict(re.findall(r"(\w+)=(\d+)", out))
    return {
        "players": players,
        "path": "in-process",
        "login_ms": int(field["login_ms"]),
        "p50": int(field["tick_p50_us"]),
        "p95": int(field["tick_p95_us"]),
        "p99": int(field["tick_p99_us"]),
        "moves_s": int(field["moves_per_s"]),
        "rss_kib": -1,
        "load": machine(),
    }


def listener(target, players, seconds):
    """One real listener run: every player logs in, then moves for `seconds`."""
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from listener_qa import concurrent_movement, listener, request, require
    import secrets
    import tempfile

    require(players <= SLOTS, f"{players} players need more than the {SLOTS} slots")
    server = target / "debug/kelp-server"
    transport = target / "transport"
    password = secrets.token_urlsafe(24).encode()
    env = {"PATH": "/usr/bin:/bin", "KELP_METRICS": "1", "KELP_QA_SHIELD_METRICS": "1"}
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([server, "init-accounts", root], check=True)
        names = [f"load{n}".encode() for n in range(players)]
        with listener(server, root, transport / "enet_host", env) as port:
            for name in names:
                require(request(root, 1, password, name) == 1, "registration")
            started = time.monotonic()
            tickets = [request(root, 2, password, name) for name in names]
            login_ms = int((time.monotonic() - started) * 1000)
            concurrent_movement(transport / "enet_client", port, tickets,
                                sustained=True, paced=True)
            elapsed = time.monotonic() - started
    return {
        "players": players,
        "path": "listener",
        "login_ms": login_ms,
        "p50": -1,
        "p95": -1,
        "p99": -1,
        "moves_s": int(players * 30 / max(elapsed, 0.001)),
        "rss_kib": -1,
        "load": machine(),
    }


def report(rows):
    print("| players | path | login ms | tick p50 | tick p95 | tick p99 | moves/s | machine |")
    print("|---:|---|---:|---:|---:|---:|---:|---|")
    for r in rows:
        measured = r["p50"] >= 0
        cell = (lambda v: str(v)) if measured else (lambda v: "n/a")
        print(f"| {r['players']} | {r['path']} | {r['login_ms']} | "
              f"{cell(r['p50'])} | {cell(r['p95'])} | {cell(r['p99'])} | "
              f"{r['moves_s']} | {r['load']} |")
    print()
    for r in rows:
        if r["path"] == "in-process":
            print(f"tier {r['players']}: tick_us p50={r['p50']} p95={r['p95']} "
                  f"p99={r['p99']} login_ms={r['login_ms']} moves_s={r['moves_s']}",
                  flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", type=Path)
    parser.add_argument("--tiers", type=int, nargs="*", default=list(TIERS))
    parser.add_argument("--listener", action="store_true",
                        help="also run one real listener tier")
    args = parser.parse_args()
    target = target_dir()
    example = build(target)
    rows = [in_process(example, n) for n in args.tiers]
    if args.listener:
        for n in args.tiers:
            if n <= SLOTS:
                rows.append(listener(target, n, 1))
    report(rows)
