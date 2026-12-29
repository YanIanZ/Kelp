# Offline staging and recovery rehearsal

Follow [the data risk register](DATA.md) first. Freeze writes, preserve a complete independent backup and export a separate static directory containing only standalone accounts.db and worlds/ with flat JSON or WRLD files. Extra files block backup to prevent silent omission. Python 3.9+, SQLite and zstd on PATH are required. Use trusted private directories on an encrypted volume. Keep all paths outside Git.

```sh
umask 077
python3 -B tools/stage_snapshot.py backup /private/export /private/backup-001
python3 -B tools/stage_snapshot.py restore /private/backup-001 /private/rehearsal-001
python3 -B tools/verify_snapshot.py /private/export --compare /private/rehearsal-001
python3 -B tools/test_stage_snapshot.py
```

Create parent directories first. Both destinations must be new and outside their source. Never point clients at these directories. A v1 backup stores unchanged bytes under data/ and writes manifest.json last with account count and SHA-256 per file. Restore requires a matching canonical manifest and recognized format. Both operations verify source and output again after copying. The manifest exposes world names and detects accidental corruption only. Store a trusted independent copy separately.

Only accept output after a successful exit and comparison. Use a local filesystem supporting directory fsync and exclusive directory rename on macOS (renamex_np) or Linux (renameat2). The tool fails closed if exclusive rename is unavailable. It copies into a private sibling directory, verifies contents and syncs files and directories before publishing the whole payload in one exclusive rename. It syncs the destination parent after publication. An existing destination always wins.

An interrupted run can leave a private .kelp-stage-* directory containing sensitive material. Isolate it and retry at a fresh path. An error after publication, including a directory sync failure, can leave a verified destination with uncertain durability. Preserve it for inspection and repeat recovery to another new path. The tool never removes a published destination.

Check expected counts independently, rehearse ancillary restores, then validate gameplay and economy before considering cutover. The snapshot format version does not change the database schema. Staff state, PostgreSQL, settings and external ledgers require separate recovery procedures.

## Inventory reconciliation

Run `python3 tools/reconcile.py before/accounts.db after/accounts.db` on frozen exports. This compares exact owners, gems and summed item counts, independent of slot order. The optional --allow-exchange flag accepts changes between item IDs 242, 1796, 7188 and 8470 at the legacy admin valuation of 1, 100, 10000 and 1000000 respectively. Use strict mode for backup checks. A match cannot establish inventory slot parity, provenance, extra metadata, bank balances, vending stock, escrow or world drop integrity.
