import shutil
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from contextlib import closing
from pathlib import Path


class Preflight(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "snapshot"
        (self.root / "worlds").mkdir(parents=True)
        self.db = self.root / "accounts.db"
        self.world = self.root / "worlds" / "demo.json"
        self.world.write_text("{}")
        with closing(sqlite3.connect(self.db)) as db:
            db.execute("CREATE TABLE accounts(name TEXT,gems INTEGER,inv TEXT,extra TEXT)")
            db.execute("INSERT INTO accounts VALUES ('secret-name',3,'[[1,2]]','{}')")
            db.commit()

    def verify(self, expected, *args):
        result = subprocess.run([sys.executable, Path(__file__).with_name("verify_snapshot.py"),
                                 self.root, *args], capture_output=True)
        self.assertEqual(result.returncode, expected, result.stderr)
        self.assertNotIn(b"secret-name", result.stdout + result.stderr)

    def test_identical_and_changed(self):
        copy = shutil.copytree(self.root, self.root.parent / "copy")
        self.verify(0, "--compare", copy)
        self.assertEqual(len(list(self.root.iterdir())), 2)
        self.world.write_text('{"x":1}')
        self.verify(1, "--compare", copy)

    def test_inventory(self):
        for raw in ("[", "[[3,true]]", "[[3,-1]]", "[[3,2147483648]]"):
            with closing(sqlite3.connect(self.db)) as db:
                db.execute("UPDATE accounts SET inv=?", (raw,))
                db.commit()
            self.verify(1)

    def test_wal(self):
        (self.root / "accounts.db-wal").touch()
        self.verify(1)

    def test_compressed(self):
        path = self.world.with_suffix(".wrld")
        header = bytes([87, 82, 76, 68, 1, 1, 0, 0, 2, 0, 0, 0])
        for raw, status in [(b"{}", 0), (b"[]", 1), (b"{} ", 1)]:
            path.write_bytes(header + subprocess.check_output(["zstd", "-qc"], input=raw))
            self.verify(status)
        path.write_bytes(path.read_bytes()[:-2])
        self.verify(1)

    def test_bad_world(self):
        self.world.write_text("[]")
        self.verify(1)
        self.world.unlink()
        self.world.with_suffix(".wrld").write_bytes(
            b"WRLD\x01\x01\0\0" + (67108865).to_bytes(4, "little") + b"\x28\xb5\x2f\xfdX")
        self.verify(1)


if __name__ == "__main__":
    unittest.main()
