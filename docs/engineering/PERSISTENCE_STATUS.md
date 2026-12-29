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

If a write fails without a clear answer, the store is read again to find out
whether the change was kept. If that is impossible, further changes are refused
until a restart.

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
- Edits, upkeep, purchases, changes of rights and `/fill` are written beside the
  simulation, and entering a stored world does not wait. The first visit to a new
  world, the market, reports, sanctions, friends, checkpoints and dialog styles still
  wait. See the [measurements](../reports/REVIEW_0_1.md#writing-beside-the-simulation).
- One journal entry can hold several receipts. Builds before this one refuse to start
  on such an entry. A clean shutdown folds the journal and leaves none.
- `ledger.wal` is compacted above 16 MiB while running.
- Two servers cannot share a store. The second one's writes are rejected.
- Ownership is enforced only with `KELP_QA_PERMISSIONS`, see [rights](PERMISSIONS.md).
- `Repository::archive_receipts` keeps receipts that stored auctions rely on. The
  listener never archives, because purchase lists and daily deals read old receipts.
- `ledger-inspect` reads files only, not PostgreSQL.
