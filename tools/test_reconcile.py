import sqlite3
import tempfile
import unittest
from contextlib import closing
from pathlib import Path
from reconcile import compare


class Reconcile(unittest.TestCase):
    def test_owner_conservation(self):
        with tempfile.TemporaryDirectory() as folder:
            def fixture(name, inv, gems=1, owner="A"):
                path = Path(folder) / name
                with closing(sqlite3.connect(path)) as db:
                    db.execute("CREATE TABLE accounts(name TEXT,gems INTEGER,inv TEXT,extra TEXT)")
                    db.execute("INSERT INTO accounts VALUES (?,?,?,'{}')", (owner, gems, inv))
                    db.commit()
                return path
            a = fixture("a", "[[242,100],[1796,99],[4,1]]")
            b = fixture("b", "[[7188,1],[4,1]]")
            compare(a, b, True)
            with self.assertRaises(ValueError):
                compare(a, b)
            for invalid in (fixture("c", "[[7188,2],[4,1]]"),
                            fixture("d", "[[7188,1],[4,1],[4,1]]"),
                            fixture("e", "[[7188,1],[4,1]]", 2),
                            fixture("f", "[[7188,1],[4,1]]", owner="B")):
                with self.assertRaises(ValueError):
                    compare(a, invalid, True)
