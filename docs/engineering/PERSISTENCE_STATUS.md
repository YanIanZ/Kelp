# Persistence status

State on 2026-12-30. There is one store and no switch for it. Gems, bags and worlds
are in the ledger. Accounts, checkpoints, dialog styles, personas and kept browser logins are small
records of their own in the same database, each replaced in one step.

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

The store is `database/kelp.redb` in the account directory, opened through Comfort. A write
is confirmed once it is synced to the disk. Every account starts with 100 gems.

## Coverage

| State | Stored | Live | Evidence |
|---|---|---|---|
| Gems, bags, receipts, daily claims | Yes | Yes | `listener::ledger` tests, `tools/listener_qa.py` |
| Foreground, background, flags | Yes | Yes | Same, plus `bags_and_tiles_agree_after_a_crash_at_every_log_position` |
| World ownership and list of worlds | Yes | Yes | `worlds_owners_and_edits_survive_crash_autosave_and_shutdown` |
| Spawn, settings, weather, access, regions | Yes | Stored, not used by the listener | `all_world_state_is_restored_exactly` |
| Containers, labels, planted seeds, damage, liquids | Yes | Stored, not used by the listener | Same |
| Running auctions, offers | Yes | With `KELP_QA_MARKET` | `auctions_survive_a_failure_at_every_write`, `every_step_is_exact_when_replies_get_lost` |
| Roles, rights, settings, audit log | Yes | Yes | `listener::ledger::land` tests, `tools/world_qa.py` |
| Friends, ignore lists, sanctions, reports | Yes | With `KELP_QA_SOCIAL` | `tools/world_qa.py` |
| Entities such as dropped items | No | No | They exist only in `entities` |
| Dialog styles, checkpoints, accounts, kept logins | Own records | Yes | `tools/listener_qa.py` |
| Status, titles and notes | Own record | Yes | `tools/world_qa.py` |

## Known limits

- Only tile edits and value are journaled. A changed setting, region or spawn is safe
  after the next save, at most five seconds later.
- The economy is one snapshot for all accounts, and every receipt is kept. Measure
  and archive before large populations.
- Auctions, offers and trades wait within a step, see the
  [audit](../reports/FOUNDATION_AUDIT.md).
- Every receipt stays in memory. Copying the economy for a snapshot, every 64 commits,
  took 0.1 ms with 1,000 receipts, 0.8 ms with 10,000 and 3.7 ms with 50,000.
- One journal entry can hold several receipts. Builds before this one refuse to start
  on such an entry. A clean shutdown folds the journal and leaves none.
- Comfort notes every write in an audit table that is never cut, about 0.1 KiB each. With 40
  commits a second that is close to 1 GiB a day. Kelp allows 64 GiB. Comfort has to offer a
  way to cut it before a long run.
- After a storage error the thread of the database ends. Kelp then refuses changes until a
  restart.
- Two servers cannot share a store. The second one does not start.
- `Repository::archive_receipts` keeps receipts that stored auctions rely on. The
  listener never archives, because purchase lists and daily deals read old receipts.
- `ledger-inspect` copies the file. Stop the server first or use a backup.

## Versions and rollback

`ledger.format` names the format of the store: 1 to 3 are file logs of earlier builds, 4 is
the database. Every build stops at a number it does not know.

| Case | Result |
|---|---|
| New directory | A database is created |
| `ledger.wal` of an earlier build | Refuses to start and names the command |
| Accounts in files, also beside a database | Refuses to start and names the command |
| `dev ledger-migrate --root DIR` | Tries it on copies and shows the content. Changes nothing |
| The same with `--apply` | Moves the ledger, if log and database agree, then the accounts, and reads them back. The old files stay unchanged |
| Interrupted while moving | No build starts until the command is repeated |
| Database is gone | Refuses to start. An empty one would look like a reset |
| Earlier build after moving | Refuses with `ledger has format 4` |

`KELP_QA_UPGRADE_FROM` with `tools/listener_qa.py` checked this on 2026-12-30 with a build of
11b3ed0, and one of 1bfdfa4 that had a database but accounts in files. Both were killed after
purchases and digging.

The accounts have a mark of their own, `.kelp-accounts`. Until it says version 2 the files
count, and repeating the command replaces what an interrupted attempt stored. The old files
still hold password hashes. Remove `id-*`, `user-*`, `checkpoint-*`, `dialogs-*` and `logins`
once there is a backup and nobody wants to go back.

To go back, stop Kelp, write `kelp-local-accounts-v1` into `.kelp-accounts`, put 3 into `ledger.format` and start the earlier build. It continues
with `ledger.wal` and the account files as they were before moving. **What happened since then is not in it.** Move
`database/` away first, because this build refuses a directory with both.

## Backups

A backup is `kelp-TIME.redb` and `kelp-TIME.json`, which has size and SHA-256 of the first and
is written last. Without it the backup is unfinished, and nothing restores it. It holds password
hashes and private messages. Keep a copy on another disk.

| Setting | Meaning |
|---|---|
| `KELP_BACKUP_DIR` | Existing directory with mode 700, outside of the account directory. Without it there are no backups |
| `KELP_BACKUP_MINUTES` | 1 to 1440, normally 60. The first backup is made at the start |
| `KELP_BACKUP_KEEP` | 1 to 1000, normally 24. Older ones are deleted after a success, other files never |

- The server goes on meanwhile. The copy is one state that existed, never a mix of two.
- `dev backup --root DIR --to DIR` makes one while the server is stopped.
- `dev restore --from FILE` only checks it, on a copy.
- Set `KELP_QA_ITEMS` for these commands to the item file of the server. Without it only the four basic
  items are known, and a player with anything else makes them stop with "unknown item".
- `dev restore --from FILE --root NEW` makes a directory from which a server can start. It
  refuses one that exists. Balances, bags, worlds and rights are compared with the backup.
- Nobody is logged in after that. Otherwise a browser that was logged out later would be back.
- **What happened after the backup is lost, also bans, removed rights and changed passwords.**
  Look at them before players come back.
- Never run the old and the restored directory side by side. Both would have the same goods.

On a full disk a backup fails, leaves nothing and is tried again after the interval. The server
goes on as long as the database has room inside its file. When it has to grow and cannot, all
changes are refused until a restart. `tools/disk_qa.py` and a unit test check that nothing
confirmed is lost.
