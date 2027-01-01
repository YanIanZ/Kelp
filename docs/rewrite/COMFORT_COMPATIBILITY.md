# Kelp and Comfort 1.8

Comfort 1.8.0-dev.1 at 511cea4, branch `engineering/v1.8-infrastructure`. Comfort itself calls
it unpublished and asks consumers to wait. The owner decided on 2026-12-31 that Kelp moves.

Kelp compiled without changes. The formats of the database and of `.kwrld` stayed, so there is
nothing to convert. A database written by Kelp with Comfort 1.7 (fab1285) is taken over by
the upgrade check of `listener_qa.py`. Going back needs the backup of before.

| Capability | In 1.8 | Kelp | Decision |
|---|---|---|---|
| Engine, tick, movement, shutdown | Yes | Used | KEEP |
| Sessions, tickets, `AuthGuardVault` | Yes | Used | KEEP |
| Limits before every packet, `ShieldEngine` | Yes | Used | KEEP |
| Passwords | Yes | Used | KEEP |
| redb, `RedbStorage` | Yes | Used for everything that is stored | REPLACE_WITH_COMFORT, done |
| Import of a file log | Yes | Used by `dev ledger-migrate` | REPLACE_WITH_COMFORT, done |
| Online backup and restore | Yes | Used, see [backups](../engineering/PERSISTENCE_STATUS.md#backups) | ADAPT_TO_COMFORT, done |
| `AtomicStore`, several records at once | Yes, each call leaves a receipt | Not used | GAME_SPECIFIC |
| `checkpoint_cas`, several records without a receipt | New | Not used yet | ADAPT_TO_COMFORT |
| `key_page`, long lists of keys | New | Not used yet | ADAPT_TO_COMFORT |
| `section_into`, reading into the same buffer | New | Not used, worlds are read once | KEEP |
| `begin_drain`, no new sessions | New | Not used, the listener closes its port first | KEEP |
| Compact Format, integer grids, LZ4 | Yes | Used for `.kwrld` | REPLACE_WITH_COMFORT, done |
| `DirtyRecords`, `Migrations` | Yes | Own journal and schemas, with tests | KEEP |
| Money ledger | Yes, money only | Own economy with items | GAME_SPECIFIC |
| ENet adapter | Another variant | Own helper process | GAME_SPECIFIC |
| Cutting the audit table | No | Needed for long runs | UPSTREAM_REQUIREMENT |
| Counters of game events, exporter | No | Printed at the end | UPSTREAM_REQUIREMENT |
| PostgreSQL adapter | Removed | Removed | Done |

Details of what is missing are in [gaps](../engineering/COMFORT_GAPS.md).

## The database compared with the file log

Apple M2, 16 GiB, release build, 2026-12-30, 32 players that build with changes collected for
10 ms, two runs each of `storage_mixed`. The machine was in use, so values are rough.

| | File log | redb |
|---|--:|--:|
| Until an edit is confirmed, p50 | 23 ms | 23 ms |
| Until an edit is confirmed, p99 | 36 and 38 ms | 55 and 71 ms |
| Simulation step, p99 | 0.5 and 1.6 ms | 4.3 and 5.1 ms |
| Steps over 50 ms | 0 | 0 |
| Processor, share of one core | 1.8 and 3.2 % | 5.7 and 6.1 % |

The slowest confirmations take longer and the step costs more, but stays far below 50 ms.
In return the database needs no pause for compaction and does not read its history at a start.
