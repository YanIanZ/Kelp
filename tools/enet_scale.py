"""Run bounded loopback ENet workloads with fresh accounts and the real listener."""
import argparse
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import time
import threading
from concurrent.futures import ThreadPoolExecutor

from listener_qa import concurrent_movement, listener, request, require


def sample_udp(port, stop):
    """Sample Linux UDP socket memory, not ENet command queues."""
    table = Path("/proc/net/udp")
    if not table.is_file():
        return ""
    address = f"0100007F:{int(port):04X}"
    peak_tx = peak_rx = samples = 0
    drops = None
    while not stop.is_set():
        with table.open() as stream:
            for line in stream:
                fields = line.split()
                if len(fields) < 13 or fields[1] != address:
                    continue
                tx, rx = (int(value, 16) for value in fields[4].split(":"))
                peak_tx, peak_rx = max(peak_tx, tx), max(peak_rx, rx)
                if drops is None:
                    drops = int(fields[-1])
                last = int(fields[-1])
                samples += 1
                break
        stop.wait(0.02)
    if not samples:
        return " udp_samples=0"
    return (f" udp_samples={samples} tx_peak_bytes={peak_tx} "
            f"rx_peak_bytes={peak_rx} socket_drops={last-drops}")


def run(target, maximum, burst):
    for key in ("KELP_PG_SOCKET", "KELP_QA_ITEMS", "KELP_QA_PORT", "KELP_QA_TRACE"):
        os.environ.pop(key, None)
    os.environ["KELP_QA_SHIELD_METRICS"] = "1"
    server = target / "release/kelp-server"
    transport = target / "transport"
    with tempfile.TemporaryDirectory(dir="/tmp") as directory:
        root = Path(directory).resolve() / "new"
        subprocess.run([server, "init-accounts", root], check=True)
        accounts = []
        with listener(server, root, transport / "enet_host") as port:
            for count in (2, 16, 32, 48):
                if count > maximum:
                    break
                while len(accounts) < count:
                    name = f"session{len(accounts)}".encode()
                    password = secrets.token_urlsafe(24).encode()
                    require(request(root, 1, password, name) == 1, "registration failed")
                    accounts.append((name, password))
                start = time.monotonic()
                tickets = [request(root, 2, password, name) for name, password in accounts]
                ready = time.monotonic()
                stop = threading.Event()
                with ThreadPoolExecutor(max_workers=1) as pool:
                    metrics = pool.submit(sample_udp, port, stop)
                    try:
                        concurrent_movement(transport / "enet_client", port, tickets, sustained=True,
                                            paced=not burst)
                    finally:
                        stop.set()
                elapsed = time.monotonic() - ready
                print(f"clients={count} login_s={ready-start:.3f} batch_s={elapsed:.3f} "
                      f"validated_moves={count*30} moves_per_s={count*30/elapsed:.1f}{metrics.result()}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", type=Path)
    parser.add_argument("--maximum", type=int, choices=[2, 16, 32, 48], default=16)
    parser.add_argument("--burst", action="store_true",
                        help="start all admissions together, which may trigger Shield rejection")
    args = parser.parse_args()
    run(args.target.resolve(), args.maximum, args.burst)
