import base64
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from check_events import blob_name, packets


class Events(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.path = self.root / "capture-01.ndjson"
        self.data = bytes([11, 0, 0, 0]) + bytes(9)
        self.row = dict(t="pkt", dir="in", kind="other", message=11, len=13)

    def write(self, *rows):
        self.path.write_text("".join(json.dumps(row) + "\n" for row in rows))

    def test_blob(self):
        name = blob_name(self.data)
        blob = self.root / name
        blob.parent.mkdir()
        blob.write_bytes(self.data)
        self.write(dict(self.row, raw_blob=name))
        self.assertEqual(list(packets(self.root))[0][6:], self.data)
        blob.write_bytes(bytes(len(self.data)))
        with self.assertRaises(ValueError):
            list(packets(self.root))

    def test_invalid(self):
        raw = base64.b64encode(self.data).decode()
        for fields in [dict(raw_blob="../outside"), dict(raw="bad"), dict(raw=raw, len=99),
                       dict(raw=raw, message=4), dict(raw=raw, channel=1),
                       dict(raw=raw, dir="out"), {}]:
            self.write(dict(self.row, **fields))
            with self.assertRaises(ValueError):
                list(packets(self.root))

    def test_stream(self):
        tool = Path(__file__).with_name("check_events.py")
        valid = dict(self.row, raw=base64.b64encode(self.data).decode())
        for code, rows in [(0, [valid]), (2, [valid, dict(self.row, raw_omitted=True)]),
                           (1, [dict(valid, dir="out", channel=0)])]:
            self.write(*rows)
            check = subprocess.run([sys.executable, tool, self.root], capture_output=True)
            self.assertEqual(check.returncode, code, check.stderr)
            self.assertNotIn(valid["raw"].encode(), check.stdout + check.stderr)
