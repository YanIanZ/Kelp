"""Read-only SQLite and world preflight for trusted offline snapshots."""
import argparse
import subprocess
import hashlib
import json
import sqlite3
import sys
from threading import Timer
from contextlib import closing
from pathlib import Path


def require(condition):
    if not condition:
        raise ValueError("snapshot invariant failed")


def reject_constant(_):
    raise ValueError("nonfinite JSON")


def document(raw):
    require(isinstance(raw, str))
    return json.loads(raw, parse_constant=reject_constant)


def check_accounts(path):
    require(path.is_file() and not path.is_symlink())
    for suffix in ("-wal", "-shm", "-journal"):
        sidecar = path.with_name(path.name + suffix)
        require(not sidecar.exists() and not sidecar.is_symlink())
    uri = path.absolute().as_uri() + "?mode=ro&immutable=1"
    with closing(sqlite3.connect(uri, uri=True)) as db:
        db.execute("PRAGMA trusted_schema=OFF")
        db.execute("PRAGMA query_only=ON")
        require(db.execute("PRAGMA integrity_check").fetchall() == [("ok",)])
        require(db.execute("SELECT type FROM sqlite_master WHERE name='accounts'").fetchone()
                == ("table",))
        count = 0
        for name, gems, inv, extra in db.execute("SELECT name,gems,inv,extra FROM accounts"):
            require(isinstance(name, str) and name.strip())
            require(type(gems) is int and gems >= 0)
            pairs = document(inv)
            require(isinstance(pairs, list) and isinstance(document(extra), dict))
            for pair in pairs:
                require(isinstance(pair, list) and len(pair) == 2)
                require(all(type(n) is int and 0 <= n < 2**31 for n in pair))
            count += 1
        return count


def check_world(path):
    with path.open("rb", buffering=0) as stream:
        if path.suffix.lower() == ".wrld":
            header = stream.read(16)
            require(header[:6] == b"WRLD\x01\x01")
            require(0 < int.from_bytes(header[8:12], "little") <= 64 * 1024**2)
            require(header[12:] == b"\x28\xb5\x2f\xfd" and stream.read(1))
            expected = int.from_bytes(header[8:12], "little")
            stream.seek(12)
            with subprocess.Popen(["zstd", "-qdc", "-M64MB"], stdin=stream,
                                  stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as proc:
                deadline = Timer(10, proc.kill)
                deadline.start()
                try:
                    payload = proc.stdout.read(expected + 1)
                    require(len(payload) == expected and proc.wait(timeout=10) == 0)
                finally:
                    deadline.cancel()
                    deadline.join()
                    if proc.poll() is None:
                        proc.kill()
            require(isinstance(document(payload.decode("utf8")), dict))
        else:
            require(path.stat().st_size <= 64 * 1024**2)
            require(isinstance(document(stream.read().decode("utf8")), dict))


def digest(path):
    h = hashlib.sha256()
    with path.open("rb", buffering=0) as stream:
        for chunk in iter(lambda: stream.read(1024**2), b""):
            h.update(chunk)
    return h.digest()


def inspect(root):
    db = root / "accounts.db"
    accounts = check_accounts(db)
    worlds = root / "worlds"
    require(worlds.is_dir() and not worlds.is_symlink())
    files = {db.name: digest(db)}
    for path in worlds.iterdir():
        if path.suffix.lower() in (".wrld", ".json"):
            require(path.is_file() and not path.is_symlink())
            check_world(path)
            files[path.name] = digest(path)
    return accounts, files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("snapshot", type=Path)
    parser.add_argument("--compare", type=Path)
    args = parser.parse_args()
    try:
        accounts, files = inspect(args.snapshot)
        if args.compare:
            require((accounts, files) == inspect(args.compare))
    except (subprocess.TimeoutExpired, OSError, ValueError, sqlite3.Error, RecursionError):
        print("Preflight failed. Check offline export, schema, records and copy integrity.",
              file=sys.stderr)
        return 1
    print(json.dumps({"accounts": accounts, "world_files": len(files) - 1,
                      "world_json_checked": True}))
    return 0


if __name__ == "__main__":
    sys.exit(main())
