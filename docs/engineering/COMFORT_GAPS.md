# What Kelp uses from Comfort, and what is missing

Pin: 511cea4, 1.8.0-dev.1. Nothing in Comfort was changed.

| Area | Used from Comfort | Kelp adds |
|---|---|---|
| Storage | `RedbStorage` as a `KeyValueStore`, `ccf` for files | One journal for money, items, tiles and rights |
| Sessions | Admission tickets, `AuthGuardVault`, session IDs | Mapping to connection slots |
| Rate limits, connection protection | `ShieldEngine` before every packet | Per-account limits for commands and chat |
| Simulation, anti-cheat | Engine movement, collision and tick | Reach, occupancy and rights of edits |
| Shutdown | `ComfortEngine::shutdown` | Folding the journal first |
| Passwords | `PasswordVault` | |

## Missing capabilities

1. Solved in 1.8, not used yet: `RedbStorage::checkpoint_cas` writes 128 records in one
   commit without a receipt. An auction still stores its intent before the payment, and
   must keep doing so until its item side has the same contract.
2. Solved in 1.8, not used yet: `RedbStorage::key_page` says whether more keys follow. Both
   are methods of the database and not of `KeyValueStore`, which Kelp uses. Until then it
   refuses at 10,000 keys, except for the journal, which it reads by number.
3. Ownership lists with roles, single rights and an audit log.
4. Counters for game events. Kelp prints its own at shutdown. An exporter is missing.
5. The ENet adapter does not speak the client's variant, so Kelp keeps its helper
   process.
6. The ledger knows money but no items, so it cannot settle an exchange.
7. The audit table of `RedbStorage` grows with every write and cannot be cut. At 40 commits a
   second it takes close to 1 GiB a day.
8. The reason of a storage error is hidden. A locked, a damaged and a missing database have
   the same message.
9. `import_wal` reads logs up to 256 MiB.

These are notes for Comfort's owners, not requests to change it now.
