"""Writes an item file that asks clients only for files they have.

Some item files name pictures of private servers. A stock client then looks for them on the
internet, finds nothing and says "A download failed". Here such an item gets the picture of
something every client knows. Names, numbers, rarity and rules stay as they are.

usage: stock_items.py ITEMS.DAT RESOURCES_OF_THE_CLIENT OUTPUT
"""
import struct
import sys
from pathlib import Path

# Shown instead of a picture that clients do not have.
SPARE = "tiles_page1.rttex"


def proton(data):
    """The checksum that clients compare before they download a file."""
    h = 0x55555555
    for byte in data:
        h = (((h << 5) | (h >> 27)) + byte) & 0xFFFFFFFF
    return h


def clean(data, resources):
    """The new file, and how many pictures and other files were replaced."""
    files = {str(f.relative_to(resources)).lower(): f for f in resources.rglob("*") if f.is_file()}
    sums, counts = {}, {"pictures": 0, "files": 0, "checksums": 0}

    def own(path):
        """Checksum of a file of the client, or None."""
        path = path.lower()
        if path not in sums:
            sums[path] = proton(files[path].read_bytes()) if path in files else None
        return sums[path]

    out, at = bytearray(data[:6]), 6
    version, number = struct.unpack_from("<hi", data)
    if version != 27:
        raise SystemExit(f"item file of version {version}, not 27")

    def skip(n):
        nonlocal at
        if at + n > len(data):
            raise SystemExit("the item file ends too early")
        out.extend(data[at:at + n])
        at += n

    def peek():
        (length,) = struct.unpack_from("<H", data, at)
        return data[at + 2:at + 2 + length]

    names = {path.rsplit("/", 1)[-1] for path in files}

    def texts(n):
        nonlocal at
        for _ in range(n):
            text = peek()
            # Movements of pictures that are not there either.
            if text.lower().endswith(b".xml") and text.decode("latin1").lower().rsplit("/", 1)[-1] not in names:
                out.extend(b"\0\0")
                at += 2 + len(text)
                counts["files"] += 1
            else:
                skip(2 + len(text))

    def put(text, checksum):
        out.extend(struct.pack("<H", len(text)) + text + struct.pack("<I", checksum))

    def named(folder, spare):
        """A file name with its checksum. Returns whether another one was put there."""
        nonlocal at
        text = peek()
        wanted = struct.unpack_from("<I", data, at + 2 + len(text))[0]
        at += 2 + len(text) + 4
        if not text:
            put(text, wanted)
            return False
        have = own(folder + text.decode("latin1"))
        if have is None:
            put(spare.encode(), own(folder + spare) if spare else 0)
            return True
        counts["checksums"] += have != wanted
        put(text, have)
        return False

    for _ in range(number):
        skip(4 + 4)
        texts(1)
        replaced = named("game/", SPARE)
        counts["pictures"] += replaced
        skip(1 + 4)
        # Place on the picture.
        if replaced:
            out.extend(b"\0\0")
            at += 2
        else:
            skip(2)
        skip(2 + 2 + 4 + 1 + 2 + 1)
        counts["files"] += named("", "")
        skip(4)
        texts(4)
        skip(16 + 4 + 4)
        texts(3)
        skip(80)
        texts(1)
        skip(13 + 4 + 4 + 25)
        texts(2)
        skip(4 + 4 + 9 + 2)
        texts(1)
        skip(4 + 1)
        texts(1)
        skip(5)
        texts(1)
    if at != len(data):
        raise SystemExit("the item file goes on after its last item")
    return bytes(out), counts


if __name__ == "__main__":
    if len(sys.argv) != 4:
        raise SystemExit(__doc__)
    source, resources, output = map(Path, sys.argv[1:])
    if not (resources / "game" / SPARE).is_file():
        raise SystemExit(f"no client files in {resources}")
    made, counts = clean(source.read_bytes(), resources)
    output.write_bytes(made)
    print(f"{output}: {len(made)} bytes, replaced {counts['pictures']} pictures and {counts['files']} "
          f"other files, corrected {counts['checksums']} checksums")
