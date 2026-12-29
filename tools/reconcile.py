"""Compare inventory and gems in two frozen SQLite exports without exposing owners."""
import argparse
from contextlib import closing
from pathlib import Path
import sqlite3
import sys

from verify_snapshot import check_accounts, document, require

# Legacy server/admin/admin_accounts.rs lock_value.
LOCKS = {242: 1, 1796: 100, 7188: 10_000, 8470: 1_000_000}


def rows(path):
    require(check_accounts(path) > 0)
    uri = path.absolute().as_uri() + "?mode=ro&immutable=1"
    with closing(sqlite3.connect(uri, uri=True)) as db:
        db.execute("PRAGMA trusted_schema=OFF")
        previous = None
        query = "SELECT name,gems,inv FROM accounts ORDER BY name COLLATE NOCASE"
        for name, gems, raw in db.execute(query):
            key = name.translate(str.maketrans("ABCDEFGHIJKLMNOPQRSTUVWXYZ",
                                               "abcdefghijklmnopqrstuvwxyz"))
            require(previous != key)
            previous = key
            items = {}
            for item, count in document(raw):
                items[item] = items.get(item, 0) + count
            yield name, gems, items


def compare(before, after, allow_exchange=False):
    from itertools import zip_longest
    with closing(rows(before)) as left, closing(rows(after)) as right:
        for a, b in zip_longest(left, right):
            require(a is not None and b is not None and a[:2] == b[:2])
            if allow_exchange:
                def locks(items):
                    return sum(items.pop(item, 0) * value for item, value in LOCKS.items())
                require(locks(a[2]) == locks(b[2]))
            require(a[2] == b[2])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("--allow-exchange", action="store_true")
    args = parser.parse_args()
    try:
        compare(args.before, args.after, args.allow_exchange)
    except (ValueError, OSError, sqlite3.Error, RecursionError):
        sys.exit("Account reconciliation failed.")
    print("Account inventory totals and gems match.")
