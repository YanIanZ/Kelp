"""Create or restore a versioned offline Kelp snapshot in a fresh directory."""
import argparse
import ctypes
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path

from verify_snapshot import inspect, require


def manifest(root):
    require(root.is_dir() and not root.is_symlink())
    require({p.name for p in root.iterdir()} == {"accounts.db", "worlds"})
    accounts, files = inspect(root)
    require({p.name for p in (root / "worlds").iterdir()} == set(files) - {"accounts.db"})
    return json.dumps({"version": 1, "accounts": accounts,
                       "sha256": {key: value.hex() for key, value in files.items()}},
                      sort_keys=True).encode("ascii")


def sync_dir(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def publish(staged, target):
    """Exclusive directory rename. No check-then-rename fallback."""
    libc = ctypes.CDLL(None, use_errno=True)
    paths = [os.fsencode(staged), os.fsencode(target)]
    require(all(b"\0" not in path for path in paths))
    if sys.platform == "darwin" and hasattr(libc, "renamex_np"):
        rc = libc.renamex_np(*paths, 4)  # RENAME_EXCL
    elif sys.platform == "linux" and hasattr(libc, "renameat2"):
        # AT_FDCWD, RENAME_NOREPLACE
        rc = libc.renameat2(-100, paths[0], -100, paths[1], 1)
    else:
        raise OSError("exclusive rename unavailable")
    if rc != 0:
        code = ctypes.get_errno()
        raise OSError(code, os.strerror(code))


def stage(source, destination, restore=False):
    require(not source.is_symlink())
    source = source.resolve(strict=True)
    target = destination.parent.resolve(strict=True) / destination.name
    require(source != target and source not in target.parents)
    original = source / "data" if restore else source
    expected = manifest(original)
    if restore:
        metadata = source / "manifest.json"
        require(metadata.is_file() and not metadata.is_symlink())
        require(metadata.stat().st_size == len(expected) and metadata.read_bytes() == expected)
    if os.path.lexists(target):
        raise FileExistsError("destination already exists")
    with tempfile.TemporaryDirectory(prefix=".kelp-stage-", dir=target.parent) as scratch:
        staged = Path(scratch) / "payload"
        staged.mkdir(mode=0o700)
        output = staged if restore else staged / "data"
        if not restore:
            output.mkdir(mode=0o700)
        (output / "worlds").mkdir(mode=0o700)
        for item in [original / "accounts.db", *(original / "worlds").iterdir()]:
            with item.open("rb") as src, (output / item.relative_to(original)).open("xb") as dst:
                shutil.copyfileobj(src, dst)
                dst.flush()
                os.fsync(dst.fileno())
        require(manifest(output) == expected == manifest(original))
        if not restore:
            with (staged / "manifest.json").open("xb") as dst:
                dst.write(expected)
                dst.flush()
                os.fsync(dst.fileno())
        sync_dir(output / "worlds")
        sync_dir(output)
        if not restore:
            sync_dir(staged)
        sync_dir(scratch)
        publish(staged, target)
        sync_dir(target.parent)
        sync_dir(scratch)
    sync_dir(target.parent)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["backup", "restore"])
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    try:
        stage(args.source, args.destination, args.action == "restore")
    except (OSError, sqlite3.Error, ValueError, RecursionError, subprocess.TimeoutExpired):
        print("Snapshot rejected or copy failed. Do not use partial output.", file=sys.stderr)
        return 1
    print("Snapshot v1 verified.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
