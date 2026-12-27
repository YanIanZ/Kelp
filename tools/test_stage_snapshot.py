import shutil
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from contextlib import closing
from pathlib import Path
from unittest.mock import patch

from stage_snapshot import manifest, stage


class StageTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.source, self.backup, self.restore = [Path(tmp.name) / n for n in ("a", "b", "c")]
        (self.source / "worlds").mkdir(parents=True)
        (self.source / "worlds/demo.json").write_bytes(b"{}")
        with closing(sqlite3.connect(self.source / "accounts.db")) as db:
            db.execute("CREATE TABLE accounts(name TEXT,gems INTEGER,inv TEXT,extra TEXT)")
            db.execute("INSERT INTO accounts VALUES ('demo',2,'[[5,1]]','{}')")
            db.commit()

    @unittest.skipUnless(shutil.which("zstd"), "zstd required")
    def test_roundtrip(self):
        frame = subprocess.check_output(["zstd", "-qc"], input=b"{}")
        (self.source / "worlds/demo2.wrld").write_bytes(
            b"WRLD\x01\x01\0\0\x02\0\0\0" + frame)
        stage(self.source, self.backup)
        stage(self.backup, self.restore, True)
        self.assertEqual(manifest(self.source), manifest(self.restore))

    def test_crash_during_restore(self):
        stage(self.source, self.backup)
        code = """
import os, sys, stage_snapshot
from pathlib import Path
stage_snapshot.shutil.copyfileobj = lambda *args: os._exit(42)
stage_snapshot.stage(Path(sys.argv[1]), Path(sys.argv[2]), True)
"""
        result = subprocess.run([sys.executable, "-B", "-c", code, self.backup, self.restore],
                                cwd=Path(__file__).resolve().parent)
        self.assertEqual(result.returncode, 42)
        self.assertFalse(self.restore.exists())
        stage(self.backup, self.restore, True)
        self.assertEqual(manifest(self.source), manifest(self.restore))

    def test_destination_created_during_copy(self):
        copy = shutil.copyfileobj

        def race(src, dst):
            self.backup.mkdir(exist_ok=True)
            copy(src, dst)

        with patch("stage_snapshot.shutil.copyfileobj", side_effect=race):
            with self.assertRaises(FileExistsError):
                stage(self.source, self.backup)
        self.assertEqual(list(self.backup.iterdir()), [])

    def test_existing_and_nested(self):
        stage(self.source, self.backup)
        with self.assertRaises(FileExistsError):
            stage(self.backup, self.source, True)
        with self.assertRaises(ValueError):
            stage(self.source, self.source / "nested")
        self.assertTrue((self.source / "accounts.db").exists())

    def test_tamper_or_unknown_version(self):
        stage(self.source, self.backup)
        meta = self.backup / "manifest.json"
        original = meta.read_bytes()
        meta.write_bytes(original.replace(b'"version": 1', b'"version": 2'))
        with self.assertRaises(ValueError):
            stage(self.backup, self.restore, True)
        meta.write_bytes(original)
        (self.backup / "data/worlds/demo.json").write_bytes(b'{"changed":true}')
        with self.assertRaises(ValueError):
            stage(self.backup, self.restore, True)
        self.assertFalse(self.restore.exists())

    def test_untracked_file_and_interrupted_copy(self):
        extra = self.source / "staff.db"
        extra.touch()
        with self.assertRaises(ValueError):
            stage(self.source, self.backup)
        extra.unlink()
        with patch("stage_snapshot.shutil.copyfileobj", side_effect=OSError):
            with self.assertRaises(OSError):
                stage(self.source, self.backup)
        self.assertFalse(self.backup.exists())


if __name__ == "__main__":
    unittest.main()
