"""Research telemetry of a real run: complete, without identities, and it adds up.

Usage: retro_qa.py [TRANSPORT [RETRO]]

Runs listener_qa.py and world_qa.py with KELP_RETRO_DIR. Changes of a bag and a balance
have to lead from one snapshot of a connection to its next one. With the program of Retro,
every file is also loaded into a temporary store.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from listener_qa import require

HERE = Path(__file__).resolve().parent


def read(path):
    header, *events = [json.loads(line) for line in path.read_text().splitlines()]
    require(header["retro"] == "telemetry" and header["origin"] == "simulation", "header")
    require([e["seq"] for e in events] == list(range(1, len(events) + 1)), "events were dropped")
    return events


def adds_up(events):
    """Returns how many snapshots were compared, how many changes were seen, and why."""
    held, compared, reasons = {}, 0, {}
    for e in events:
        who, what = e.get("actor"), e["event"]
        kind = what["type"]
        bag, _ = held.setdefault(who, ({}, None))
        if kind == "inventory_snapshot":
            now = {s["item"]: s["count"] for s in what["slots"]}
            if held[who][1] is not None:
                require({k: v for k, v in bag.items() if v} == now, f"bag of {who}: {bag} {now}")
                compared += 1
            held[who] = (now, held[who][1])
        elif kind == "property" and what["name"] == "balance":
            before = held[who][1]
            require(before in (None, int(what["value"])), f"balance of {who}: {before} {what}")
            held[who] = (bag, int(what["value"]))
        elif kind == "inventory_delta":
            bag[what["item"]] = bag.get(what["item"], 0) + what["delta"]
            require(bag[what["item"]] >= 0, "negative count")
            reasons[what["reason"]] = reasons.get(what["reason"], 0) + 1
        elif kind == "currency_delta":
            held[who] = (bag, held[who][1] + what["delta"])
            require(held[who][1] >= 0, "negative balance")
            reasons["currency"] = reasons.get("currency", 0) + 1
    return compared, reasons


def main(transport, retro):
    with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
        tmp = Path(tmp).resolve()
        runs = []
        for script, arguments in (("listener_qa.py", []), ("world_qa.py", [str(transport)])):
            out = tmp / script[:-3]
            out.mkdir()
            env = dict(os.environ, KELP_RETRO_DIR=str(out))
            runs.append((out, subprocess.Popen([sys.executable, "-B", HERE / script, *arguments],
                                               env=env, stdout=subprocess.PIPE,
                                               stderr=subprocess.STDOUT)))
        for out, run in runs:
            output = run.communicate(timeout=300)[0].decode()
            require(run.returncode == 0, f"{out.name} failed:\n{output[-2000:]}")
            require("telemetry incomplete" not in output, "telemetry incomplete")
        total, compared, reasons = 0, 0, {}
        files = sorted(tmp.glob("*/*.ndjson"))
        for path in files:
            require(path.stat().st_mode & 0o777 == 0o600, "mode of a file")
            text = path.read_text()
            for name in ("LocalTester", "Alpha", "Bravo", "Charlie", "ltoken"):
                require(name not in text, f"{name} in {path.name}")
            if not text.endswith("\n"):
                continue  # A killed server may leave half a line.
            events = read(path)
            total += len(events)
            seen, why = adds_up(events)
            compared += seen
            for k, v in why.items():
                reasons[k] = reasons.get(k, 0) + v
        for reason in ("harvest", "place", "purchase", "currency"):
            require(reasons.get(reason), f"no {reason}")
        require(compared > 0, "no snapshots to compare")
        print(f"{len(files)} files, {total} events, {compared} snapshots add up, {reasons}")
        if retro:
            home = tmp / "store"
            call = [retro, "--home", home]
            quiet = {"check": True, "stdout": subprocess.DEVNULL}
            subprocess.run([*call, "init"], **quiet)
            subprocess.run([*call, "source-add", "kelp-qa", "--class", "kelp_telemetry", "--basis",
                            "synthetic test run", "--authorized-by", "retro_qa"], **quiet)
            subprocess.run([*call, "ingest", "--source", "kelp-qa", "--format", "telemetry",
                            *files], **quiet)
            subprocess.run([*call, "audit"], **quiet)
            print(f"Retro loaded all {len(files)} files")


if __name__ == "__main__":
    main(Path(sys.argv[1] if len(sys.argv) > 1 else "target/transport").resolve(),
         Path(sys.argv[2]).resolve() if len(sys.argv) > 2 else None)
