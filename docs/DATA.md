# Kelp migration risk register

## Fresh Kelp storage

Kelp creates new accounts. No legacy data transfer is required. Keep all legacy databases and archives outside Kelp runtime paths. Never attach old credentials, permissions, possessions or claims to a new account by matching an ID, name or device. Verify that reused names receive only new-account defaults.

- **Worlds** start fresh. Any future reuse requires a separate review of owner IDs, locks, access lists, guild roles and embedded player data. Quarantine the whole world on an unresolved reference. Never silently unlock it.
- **Shared economy** starts empty. World approval cannot authorize bank, marketplace, escrow, vending, drop or receipt transfer. Block activation of any proposed shared records with unresolved claims, including those embedded in world tiles. Never credit a new account to clear an orphan.
- **Recovery** uses Kelp-only backups. Restore into isolation and verify owner links, balances, inventory, world access and pending transactions before resuming writes. Test missing owners and colliding names with synthetic fixtures. Keep both systems separate during rollback. Freeze and preserve any Kelp writes before switching traffic back.

## Optional legacy archive risks

The following controls apply only when rehearsing recovery of the original installation. They do not authorize import into Kelp. Source paths are relative to the legacy Rust server's src directory.

| Risk | Evidence | Legacy recovery control |
|---|---|---|
| Critical, divergent balances | db/store.rs Store::open_root can fall back to SQLite after PostgreSQL failure | Confirm authoritative backend and last transaction per installation. Stop on ambiguity. Never merge by latest timestamp alone. |
| Critical, duplicated purchases | db/store.rs checkout_receipts and save_inventory_pair, db/postgres.rs bank_accounts and player_market | Preserve both unique purchase keys and atomic bilateral writes. Reconcile balances, lock denominations, drops, vending and outstanding escrow per owner. Replay each receipt twice in staging. |
| High, silent item loss | db/store.rs find defaults malformed inventory and extra JSON | Validate raw records first. Preserve unknown fields and pair ordering. Quarantine failures without rewriting. |
| High, account takeover | SQLite case-insensitive name keys, guest_devices and role fields | Preserve alias links and name comparisons. Review privileged identities separately. Restrict backup access and encrypt at rest. |
| High, world corruption | world/world.rs decode_wrld and parse, server/systems/world_menu.rs | Preserve legacy JSON, WRLD, backups and directory metadata together. Decode every world with size bounds and compare ownership, locks, tiles and item counts before enabling saves. |
| High, incomplete restore | server/admin/staff/store.rs and db/postgres.rs | Include staff records, settings, guilds, market, identity, catalog version and auxiliary files in the recovery set. |

## Optional offline SQLite preflight

Freeze writers and drain pending saves. Preserve the entire installation including SQLite journals. Use SQLite's backup API to produce separate consistent standalone databases. For PostgreSQL also take a consistent database dump and restore into isolation. Record versions and file checksums privately. Keep immutable originals and test recovery on copies.

Run `python3 tools/verify_snapshot.py /isolated/database` on a trusted, static export containing accounts.db and worlds/. Add `--compare /restored/database` to require identical account database and active world bytes. Python 3.9+ with SQLite and the zstd CLI are required. A nonzero result means the archive failed preflight. No records, paths or hashes are printed.

This checks SQLite integrity, selected account fields, inventory shape, JSON syntax and WRLD header bounds. It also checks zstd decoding, decoded size and JSON object shape. It cannot detect missing source records, validate item semantics, compare converted schemas or certify economy parity. Empty snapshots need independent count verification. Comparison excludes ancillary files. The archive tools do not verify PostgreSQL. See [offline staging](STAGING.md) for scope and limitations.

Keep staging isolated from payments and live clients. On rehearsal failure discard staging and restart the frozen original with its matching binaries and configuration. After any new writes, freeze again and reconcile the delta before rollback to prevent lost transactions.
