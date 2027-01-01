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
import json
import os
from pathlib import Path
import re
import select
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
    out = subprocess.check_output(
        ["cargo", "metadata", "--offline", "--no-deps", "--format-version", "1"], text=True)
    return Path(json.loads(out)["target_directory"])


def build(target):
    subprocess.run(
        ["cargo", "build", "--offline", "--locked", "--example", "session_load"],
        check=True, stdout=subprocess.DEVNULL)
    return target / "debug/examples/session_load"


def in_process(example, players, seconds=60):
    out = subprocess.check_output([str(example), str(players), str(seconds)], text=True)
    field = dict(re.findall(r"(\w+)=(\d+)", out))
    return {
        "players": players,
        "path": "in-process",
        "login_ms": int(field["login_ms"]),
        "p50": int(field["tick_p50_us"]),
        "p95": int(field["tick_p95_us"]),
        "p99": int(field["tick_p99_us"]),
        "moves_s": int(field["moves_per_s"]),
        "seconds": int(field["seconds"]),
        "rss_kib": -1,
        "load": machine(),
    }


def listener(target, players, seconds):
    """One real listener run: every player logs in, then moves for `seconds`.

    The server's own `qa metrics` line (stderr, with KELP_METRICS=1) is read back
    after it stops, so the listener row carries real tick percentiles.
    """
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from listener_qa import concurrent_movement, request, require
    import secrets
    import signal
    import tempfile
    import threading

    require(players <= SLOTS, f"{players} players need more than the {SLOTS} slots")
    server = target / "debug/kelp-server"
    transport = target / "transport"
    password = secrets.token_urlsafe(24).encode()
    env = {"PATH": "/usr/bin:/bin", "KELP_METRICS": "1", "KELP_QA_SHIELD_METRICS": "1"}
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([server, "init-accounts", root], check=True)
        names = [f"load{n}".encode() for n in range(players)]
        with subprocess.Popen([server, "loopback", root, transport / "enet_host"],
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                              env=env, text=True) as process:
            require(select.select([process.stdout], [], [], 30)[0], "startup timeout")
            status = json.loads(process.stdout.readline())
            require(status["event"] == "ready", "missing readiness")
            port = str(status["port"])
            errors = []
            reader = threading.Thread(
                target=lambda: errors.extend(process.stderr), daemon=True)
            reader.start()
            try:
                for name in names:
                    require(request(root, 1, password, name) == 1, "registration")
                started = time.monotonic()
                tickets = [request(root, 2, password, name) for name in names]
                login_ms = int((time.monotonic() - started) * 1000)
                # Each client sends one move per reply and holds the session for the
                # whole run, so `replies` is chosen to last `seconds`.
                replies = max(2, int(seconds) * 10)
                os.environ["KELP_QA_REPLIES"] = str(replies)
                moving = time.monotonic()
                concurrent_movement(transport / "enet_client", port, tickets,
                                    sustained=True, paced=True,
                                    wait=seconds + 30)
                elapsed = time.monotonic() - moving
            finally:
                if process.poll() is None:
                    process.send_signal(signal.SIGINT)
                try:
                    require(process.wait(timeout=6) == 0, "unclean server shutdown")
                except subprocess.TimeoutExpired:
                    process.kill()
                    raise
            reader.join(timeout=2)
    ticks = {}
    for line in errors:
        if line.startswith("qa metrics "):
            try:
                ticks = json.loads(line[len("qa metrics "):])
            except ValueError:
                ticks = {}
    step = ticks.get("step_us") or {}
    event = ticks.get("event_us") or {}
    require(step.get("n", 0) > seconds * 10 and event.get("n", 0) > players * replies, f"no measurement of this run: {ticks}")
    return {
        "players": players,
        "path": "listener",
        "login_ms": login_ms,
        "p50": int(step.get("p50", -1)),
        "p95": int(step.get("p95", -1)),
        "p99": int(step.get("p99", -1)),
        "event_p50": int(event.get("p50", -1)),
        "event_p99": int(event.get("p99", -1)),
        "moves_s": int(players * replies / max(elapsed, 0.001)),
        "seconds": int(seconds),
        "rss_kib": int(ticks.get("rss_kib", -1)),
        "load": machine(),
    }


def report(rows):
    print("| players | path | seconds | login ms | tick p50 | tick p95 | tick p99 | event p50 | event p99 | moves/s | machine |")
    print("|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---|")
    for r in rows:
        measured = r["p50"] >= 0
        cell = (lambda v: str(v)) if measured else (lambda v: "n/a")
        print(f"| {r['players']} | {r['path']} | {r['seconds']} | {r['login_ms']} | "
              f"{cell(r['p50'])} | {cell(r['p95'])} | {cell(r['p99'])} | "
              f"{r.get('event_p50', 'n/a')} | {r.get('event_p99', 'n/a')} | "
              f"{r['moves_s']} | {r['load']} |")
    print()
    for r in rows:
        print(f"tier {r['players']} ({r['path']}, {r['seconds']} s): tick_us "
              f"p50={r['p50']} p95={r['p95']} p99={r['p99']} "
              f"login_ms={r['login_ms']} moves_s={r['moves_s']}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", type=Path)
    parser.add_argument("--tiers", type=int, nargs="*", default=list(TIERS))
    parser.add_argument("--seconds", type=int, default=60,
                        help="how long each tier keeps its players moving")
    parser.add_argument("--listener", action="store_true",
                        help="also run one real listener tier")
    args = parser.parse_args()
    seconds = max(1, args.seconds)
    target = target_dir()
    example = build(target)
    rows = [in_process(example, n, seconds) for n in args.tiers]
    if args.listener:
        for n in args.tiers:
            if n <= SLOTS:
                rows.append(listener(target, n, seconds))
    report(rows)
