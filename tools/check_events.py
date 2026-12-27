"""Trusted offline packet exports only. Stream to Rust without writing raw data."""
import base64
import json
from pathlib import Path
import re
import struct
import subprocess
import sys


MAX = 8 * 1024**2


def blob_name(data):
    # Match the legacy capture writer's FNV-1a filename convention.
    value = 0xcbf29ce484222325
    for byte in data:
        value = ((value ^ byte) * 0x100000001b3) & 0xffffffffffffffff
    return f"blobs/{value:016x}-{len(data)}.bin"


def packets(root):
    for path in sorted(root.glob("capture-*.ndjson")):
        if path.is_symlink() or not path.is_file():
            raise ValueError("symlink")
        with path.open("rb") as source:
            while line := source.readline(2 * MAX + 1):
                if len(line) > 2 * MAX:
                    raise ValueError("record too long")
                row = json.loads(line)
                if not isinstance(row, dict):
                    raise ValueError("invalid record")
                if row.get("t") != "pkt":
                    continue
                direction = {"in": 0, "out": 1}[row["dir"]]
                if "raw" in row:
                    if len(row["raw"]) > 4 * ((MAX + 2) // 3):
                        raise ValueError("oversized inline data")
                    data = base64.b64decode(row["raw"], validate=True)
                elif "raw_blob" in row:
                    name = row["raw_blob"]
                    if not re.fullmatch(r"blobs/[0-9a-f]{16}-[0-9]+\.bin", name):
                        raise ValueError("unexpected blob name")
                    blob = root / name
                    if blob.parent.is_symlink() or blob.is_symlink() or not blob.is_file():
                        raise ValueError("invalid blob")
                    with blob.open("rb") as f:
                        data = f.read(MAX + 1)
                    if blob_name(data) != name:
                        raise ValueError("blob metadata mismatch")
                else:
                    if row.get("raw_omitted") is not True:
                        raise ValueError("missing data")
                    yield None
                    continue
                if not 4 <= len(data) <= MAX:
                    raise ValueError("invalid size")
                if row["message"] != int.from_bytes(data[:4], "little"):
                    raise ValueError("kind mismatch")
                if row["kind"] != "text" and row["len"] != len(data):
                    raise ValueError("length mismatch")
                channel = row.get("channel", 0 if direction == 0 else None)
                if type(channel) is not int or channel != 0:
                    raise ValueError("invalid channel")
                yield struct.pack("<BBI", direction, channel, len(data)) + data


def main(root):
    omitted = 0
    with subprocess.Popen(["cargo", "run", "--locked", "--offline", "--quiet",
                           "--example", "check_events"], stdin=subprocess.PIPE) as proc:
        for event in packets(root):
            if event is None:
                omitted += 1
            else:
                proc.stdin.write(event)
    print("omitted=", omitted)
    return proc.returncode or (2 if omitted else 0)


if __name__ == "__main__":
    try:
        sys.exit(main(Path(sys.argv[1])))
    except (OSError, ValueError, KeyError, TypeError, struct.error):
        sys.exit("Capture rejected. Check export schema, blobs and sizes.")
