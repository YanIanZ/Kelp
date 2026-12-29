"""Moves one ledger between an older and the current server, with crashes in between.

Usage: journal_compat.py OLD_SERVER NEW_SERVER ENET_HOST
Works on disposable accounts only. Build the older server from its own checkout.
"""
import hashlib
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time

ENV = dict(os.environ, KELP_QA_TERRAIN="toolkit", KELP_QA_STORAGE="toolkit")


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def start(binary, root, host):
    """The server once it is ready, or its error output."""
    process = subprocess.Popen([binary, "loopback", root, host], env=ENV, text=True,
                               stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    line = process.stdout.readline()
    if "ready" in line:
        return process, ""
    _, errors = process.communicate(timeout=15)
    require(process.returncode != 0, "server ended without an error")
    (root / "control.sock").unlink(missing_ok=True)
    return None, errors


def stop(process, how, root):
    process.send_signal(how)
    process.wait(timeout=15)
    process.stdout.close()
    process.stderr.close()
    (root / "control.sock").unlink(missing_ok=True)


def opens(binary, root, host, how=signal.SIGINT):
    process, errors = start(binary, root, host)
    require(process, f"refused: {errors[-300:]}")
    time.sleep(0.3)
    stop(process, how, root)


def state(binary, log):
    text = subprocess.check_output([binary, "dev", "ledger-inspect", "--in", log], text=True)
    require("reconciled" in text, "ledger does not add up")
    # Balances and items, without what depends on how much of the journal is folded.
    return sorted(line for line in text.splitlines() if "credits" in line)


def main(old, new, host):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve() / "accounts"
        subprocess.run([old, "init-accounts", root], check=True)
        log, backup = root / "ledger.wal", Path(tmp) / "backup.wal"
        opens(old, root, host, signal.SIGKILL)
        opens(new, root, host)
        print("Upgrade: the new server opens a ledger the old one left in a crash.")
        # A crash right after several purchases were stored as one entry.
        log.unlink()
        subprocess.run(["cargo", "test", "-q", "--locked", "--lib", "journal_fixture", "--",
                        "--ignored"], env=dict(os.environ, KELP_FIXTURE=str(log)), check=True,
                       stdout=subprocess.DEVNULL)
        log.chmod(0o600)
        shutil.copy2(log, backup)
        before, wanted = digest(log), state(new, log)
        require(wanted, "fixture without accounts")
        process, errors = start(old, root, host)
        require(process is None, "the old server opened entries it cannot understand")
        require("later" in errors, f"unexpected refusal: {errors[-300:]}")
        require(digest(log) == before, "the old server changed a ledger it refused")
        print("Downgrade after a crash: refused, and not one byte changed.")
        opens(new, root, host)
        require(state(new, log) == wanted, "recovery changed balances")
        print("Recovery: the new server restores everything and folds the journal.")
        opens(old, root, host)
        require(state(new, log) == wanted, "the old server changed balances")
        print("Downgrade after a clean stop: the old server continues with the same state.")
        opens(new, root, host, signal.SIGKILL)
        shutil.copy2(backup, log)
        opens(new, root, host)
        require(state(new, log) == wanted, "backup differs")
        print("Backup taken after the crash: restored with the same state.")


if __name__ == "__main__":
    require(len(sys.argv) == 4, __doc__)
    main(*(Path(p).resolve() for p in sys.argv[1:]))
