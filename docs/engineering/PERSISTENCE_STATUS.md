# Persistence status

State on 2026-12-29. "Live" means used by the listener with
`KELP_QA_STORAGE=toolkit`. Default listeners keep using bag files or migrations
001 to 006 and do not store terrain.

## How it works

One journal entry holds everything a commit changes: balances, bags and tiles. The
order is always validate, store, publish.

1. A purchase writes one entry to `journal`. Blocks edited within one simulation step
   share one entry, and clients see them only after it is stored.
2. Every five seconds changed worlds are saved one after another, as a delta or, when more than a
   third changed, as a full snapshot. Every 64 commits the economy is saved.
3. Entries are deleted once both snapshots contain them. Deleting an entry whose
   world is not saved yet is refused.
4. On start, snapshots are loaded, the remaining entries applied, totals of money
   and items checked, and everything folded. A mismatch stops the start.
5. SIGINT folds everything. SIGKILL loses nothing that was confirmed.

### Changes before they are stored

Changes apply in memory, are written together by another thread, and players hear of
them afterwards. Writing begins after 10 ms or with the next step.

- Later changes build on earlier ones. They are in the same or a later entry, so a
  failed entry takes them along. A right that was not stored cannot leave a block behind.
- Auctions and trades wait until everything before them is stored.
- Bans, pardons, reports and friendships count once stored. Rights count at once.
- After an error the store is read again. Finding nothing proves nothing, because a
  write that ran out of time may still arrive. Kelp then writes an empty entry with the
  same number. If that works, the lost entry can never arrive and is taken back. If not,
  the entry is there and is kept.
- If neither can be found out, nothing is taken back, players are told that the result
  is unknown, and all changes are refused until a restart.
- At most 256 changes wait. Further ones are refused with "Storage is busy".

Files: `ledger.wal` in the account directory. PostgreSQL: Comfort's own tables in
`kelp_qa`, created on first use. Old records are never read or changed, so moving to
this store needed no reset and no migration. Every account starts with 100 credits.

## Coverage

| State | Stored | Live | Evidence |
|---|---|---|---|
| Credits, bags, receipts, daily claims | Yes | Yes | `listener::ledger` tests, `tools/listener_qa.py`, `tools/postgres_qa.sh` |
| Foreground, background, flags | Yes | Yes | Same, plus `bags_and_tiles_agree_after_a_crash_at_every_log_position` |
| World ownership and list of worlds | Yes | Yes | `worlds_owners_and_edits_survive_crash_autosave_and_shutdown` |
| Spawn, settings, weather, access, regions | Yes | Stored, not used by the listener | `all_world_state_is_restored_exactly` |
| Containers, labels, planted seeds, damage, liquids | Yes | Stored, not used by the listener | Same |
| Running auctions, offers | Yes | With `KELP_QA_MARKET` | `auctions_survive_a_failure_at_every_write`, `every_step_is_exact_when_replies_get_lost` |
| Roles, rights, settings, audit log | Yes | With `KELP_QA_PERMISSIONS` | `listener::ledger::land` tests, `tools/world_qa.py` |
| Friends, ignore lists, sanctions, reports | Yes | With `KELP_QA_SOCIAL` | `tools/world_qa.py` |
| Entities such as dropped items | No | No | They exist only in `entities` |
| Dialog styles, checkpoints, accounts | Old store | Yes | Unchanged |

## Known limits

- Only tile edits and value are journaled. A changed setting, region or spawn is safe
  after the next save, at most five seconds later.
- The economy is one snapshot for all accounts, and every receipt is kept. Measure
  and archive before large populations.
- Auctions, offers, trades and looking up account names wait within a step, see the
  [audit](../reports/FOUNDATION_AUDIT.md).
- One journal entry can hold several receipts. Builds before this one refuse to start
  on such an entry. A clean shutdown folds the journal and leaves none.
- `ledger.wal` is compacted above 16 MiB while running.
- Two servers cannot share a store. The second one's writes are rejected.
- Ownership is enforced only with `KELP_QA_PERMISSIONS`, see [rights](PERMISSIONS.md).
- `Repository::archive_receipts` keeps receipts that stored auctions rely on. The
  listener never archives, because purchase lists and daily deals read old receipts.
- `ledger-inspect` reads files only, not PostgreSQL.

## Versions and rollback

Every document names its kind and version. The journal is still version 1. An entry with
several receipts has the additional field `later`. Builds up to 277a91b do not know it.
Raising the version instead would have made every entry unreadable for them, also after
a clean stop.

| Case | Result |
|---|---|
| Older ledger, also after a crash, newer build | Opens |
| Newer ledger after a clean stop, 277a91b | Opens, the journal is folded and empty |
| Newer ledger after a crash, 277a91b | Refuses to start with `unknown field later`. The file is unchanged |
| The same ledger, newer build | Recovers everything |
| Copy of the file from after the crash | Restores the same state |

Checked with `tools/journal_compat.py` against a real build of 277a91b, with the file
log. PostgreSQL uses the same entries, but this was not run there. Ledgers from before
Comfort 1.6 and worlds with roles have older limits, see the
[integration status](../reports/INTEGRATION_STATUS.md#migration).

To go back to an older build:

1. Stop with SIGINT and wait for the end. After a crash, start and stop the newer build
   once.
2. Copy `ledger.wal`, or run `pg_dump`. Do not copy the file while Kelp runs.
3. Start the older build. If it refuses, nothing was changed. Continue with the newer.
