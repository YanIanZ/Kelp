# Review for 0.1.0-dev

2026-12-29, branch `feature/toolkit-next` after a1156bc. Reviewed in the order of the
pull requests: #2 (accounts, admission, sessions, network helper), #3 (concurrent
clients), #4 (rights, ledger, hub, storage).

This is a **self-review** by the author of the code. The independent review is still
open and belongs to 0.9.1.

## Confirmed and fixed

| # | Severity | Finding | Cause | Correction | Test |
|---|---|---|---|---|---|
| 1 | High | A banned account could log in and keep playing | `SanctionKind::Ban` existed, but nothing read it and no command set it | One check where all game tickets are issued. A ban ends sessions, unused tickets and pending handoffs. `/ban`, `/tempban`, `/unban` | `listener::hub::tests`, `tools/world_qa.py` |
| 2 | High | After about an hour of building by one player, or minutes with several, a crash made the next start impossible | 16 journal entries were deleted every 5 seconds while one player writes about 30. Recovery refuses 10,000 or more | Deletion keeps pace with the backlog. Recovery reads entries by number and has no maximum | `a_long_session_can_be_recovered_after_a_crash` |
| 3 | High | With 64 players building, 114 to 120 of 120 simulation steps took longer than 50 ms | One disk sync of 3 ms per edited block | All edits of a step are one journal entry. Clients see an edit only once it is stored | `edits_of_one_step_are_one_write_and_survive_a_crash`, `a_failed_batch_is_taken_back_completely` |
| 4 | Medium | `/pardon` reported success while the player stayed restricted | It ended one sanction, although several can overlap | Ends all of the kind | `a_ban_ends_sessions_and_refuses_logins_until_lifted` |
| 5 | Medium | A sanction or pardon counted before it was stored | It was changed in memory first. If storing and reloading both failed, it stayed | Changes are made on a copy and published after storing | Review only |
| 6 | Medium | `ledger.wal` grew without limit while running, about 320 bytes per edit | It was compacted only at start and shutdown | Compacted above 16 MiB once four times its last size | `the_log_shrinks_while_running_and_loses_nothing` |
| 7 | Low | An error of `accept` on the control socket, such as too many open files, stopped the server | The error ended the loop | Logged and tried again after a second | Review only |

## Fixed afterwards, for 0.3.0 and 0.5.0

| # | Severity | Finding | Correction | Test |
|---|---|---|---|---|
| 8 | Low | One silent client of the control socket delayed every login for up to 10 seconds | Up to 16 requests are read side by side for at most 2 seconds each, and answered one after another | `silent_control_clients_do_not_delay_a_login` |
| 9 | Medium | The simulation waited for the disk in every step with edits or upkeep | Both are written by other threads, see [below](#writing-beside-the-simulation) | `edits_on_top_of_a_failed_batch_go_with_it` |
| 10 | Low | Steps were scheduled from the late start of the last one, so waits counted in steps took about a tenth longer, by calculation | The step number comes from the clock | None of its own |
| 11 | Medium | Every game session ended 15 minutes after login, even during play | Extended while connected, as the owner decided. Logout, bans and new logins still end it | `connected_players_stay_until_revoked` |
| 12 | Low | Closed reports and ended sanctions were never deleted | Kept for 90 and 365 days, as the owner decided. Checked at start and hourly, with `KELP_QA_STORAGE` | `old_records_are_deleted_from_the_store` |
| 13 | Low | Purchases, changes of rights, `/fill` and entering a stored world waited for the disk within a step | They join the batch of edits. The player is told once it is stored, and all of it is taken back if it is not | `nothing_waits_for_a_stuck_disk_and_all_of_it_counts_or_none`, `answers_and_their_effects_wait_for_the_store` |
| 14 | High | A write that timed out could arrive after Kelp had looked for it, not found it and taken the change back | An empty entry with the same number settles it | `a_write_that_arrives_late_is_kept_or_can_never_arrive` |
| 15 | Medium | After a storage error the simulation read the whole store again, and waited when 256 changes were pending | Both beside the simulation, further changes are refused | `a_stuck_disk_fills_a_bounded_queue_and_refuses_the_rest`, `storage_stall` |
| 16 | Low | New worlds, reports, sanctions, friends, checkpoints and dialog styles waited for the disk within a step | Written by other threads. Who enters a new world gets the map once it is stored | `waiting_for_a_new_world_is_bounded_and_ends_with_the_connection`, `records_count_once_stored_and_unknown_results_are_looked_up` |

Bans are separate from world bans, which are entries in the list of one world. They
use the time of day and survive restarts, SIGKILL and a start without
`KELP_QA_STORAGE`. Setting or lifting one needs `KELP_QA_STORAGE`, because it would
otherwise be lost. Operators cannot ban each other. A refused login looks like any other
failed login, since the control protocol has no reason codes.

## Confirmed and open

| Severity | Finding | Planned |
|---|---|---|
| Low | Browser refresh tokens still end 15 minutes after login. A browser logout after that no longer reaches a session that is still playing. Disconnecting or a new login does | 0.4.0, with Nemo |
| Low | Auctions, offers, trades and account names still wait within a step, see the [audit](FOUNDATION_AUDIT.md) | 0.9.0, the market is frozen |
| Unknown | `tools/listener_qa.py` failed once at the Store page while PostgreSQL QA was compiling. It then passed 45 times, also under load. The cause is not proven, finding 10 is a candidate | Watch |

No defect was found in `permissions::access`, the account files, the packet decoder,
the network helper or its macOS sandbox. Linux has no such sandbox.

## CI

`Cargo.toml` pins Comfort 566315e. That commit exists only in a local clone, so GitHub
answers `revision not found`. Pull requests #2 and #3 pin the published 14b1526 and pass.

Kelp also builds and passes its tests against the published Comfort `main` (48ce9ad).
That was **not** adopted: it is 58 commits older and lacks, among others, the version
floor of deleted keys, the stop after a failed directory sync, limits for PostgreSQL
waits and the correction of the tick period.

Needed from the Comfort maintainer: publish 566315e on any branch of
`YanIanZ/Comfort`. The repository is public, so this publishes the 1.6 development:

```sh
git -C comfort-next push https://github.com/YanIanZ/Comfort.git 566315eca53d4bde613d9a80e61244609e2c4ca6:refs/heads/engineering/v1.6
```

Nothing in Kelp has to change afterwards. Running the workflow again is enough.

## Storage measurements

Apple M2, internal disk, release build. Players edit six blocks a second. Both ways ran
alternately, because other programs were active. Milliseconds per step, 120 steps each.

| Building | Each edit stored, p50 / p95 / p99 | One entry per step, p50 / p95 / p99 | Steps over 50 ms |
|--:|--:|--:|--:|
| 8 | 6.4 / 10.1 / 11.8 | 3.5 / 4.9 / 6.2 | 0, now 0 |
| 32 | 26.0 / 31.0 / 32.1 | 3.7 / 4.3 / 5.2 | 5, now 0 |
| 64 | 55.0 / 81.6 / 95.6 | 4.1 / 28.0 / 65.5 | 120, now 12 |
| 64, repeated | 52.1 / 59.1 / 64.0 | 3.5 / 5.0 / 7.7 | 114, now 0 |

In the first run with 64 both ways had pauses at the same time. An earlier run of the new
way, right after a compile, had pauses of up to 1.3 seconds. A third run on a busy machine had pauses of
0.5 and 1.0 seconds with both ways. They are attributed to the disk, which was not proven.

- One synced commit: p50 3.0, p95 3.2, p99 4.0 ms, 377 per second. Without sync 8 µs, so
  the processor is not the limit.
- Upkeep (saving, deleting old entries) comes on top: p50 up to 4.7 ms.
- Compacting a log of 17 MB with 3.6 MB of live data took 45 ms. It now runs beside the simulation.
- Peak memory of the whole measurement was 9 MB.

### Writing beside the simulation

Measured after the correction of finding 9, same machine, with other programs active.
"Waits" finishes all storage work within the step, "goes on" is what the listener does.
Milliseconds, 120 steps each, upkeep included.

| Building | Step waits, p50 / p95 / p99 | Step goes on, p50 / p95 / p99 | Steps over 50 ms |
|--:|--:|--:|--:|
| 32 | 5.8 / 7.9 / 12.7 | 0.10 / 0.27 / 2.1 | 0, now 0 |
| 64 | 8.2 / 13.8 / 15.5 | 0.07 / 0.11 / 0.21 | 0, now 0 |
| 64, repeated | 34.0 / 65.1 / 80.0 | 0.07 / 0.12 / 0.32 | 21, now 0 |

An edit is shown once it is stored, and the listener looks every 10 ms. That took 11 ms
at p50 and up to 36 ms, against 6 to 8 ms at p50 in the quiet runs before.

- At most one batch is being written and one is open. A full open batch of 256 edits
  waits for the disk, which bounds the queue.
- If a batch is not stored, the edits made on top of it are taken back too.
- A copy of a world or the economy is written only after the batch it contains. Without
  that order the test finds a block both in the world and in the bag.

Requests other than edits, one builder active, file log, two runs each of 30 requests.
"Waits" stores each request within the step. Milliseconds, p50 / highest.

| Request | Waits | Goes on |
|---|--:|--:|
| Purchase | 2.9 / 8.2 and 3.0 / 6.0 | 0.03 / 0.18 and 0.03 / 0.16 |
| Change of rights | 2.9 / 4.0 and 3.2 / 5.2 | 0.01 / 0.02 and 0.01 / 0.13 |
| Entering a stored world | 3.3 / 6.0 and 3.0 / 5.7 | 0.15 / 0.48 and 0.16 / 0.57 |

These runs are the baseline before changes were written early, see the next table.
Repeat with
`cargo test --release --lib storage_requests -- --ignored --nocapture`.

#### Mixed load and confirmation

64 players build six times a second, and in every step one more buys, changes rights or
enters. Two runs of 200 steps and about 3,950 changes each. Milliseconds, ranges of both.

| Store | Writing begins | Step blocked, p50 / p99 / highest | Until confirmed, p50 / p95 / p99 / highest | Commits/s | Processor | Memory |
|---|---|--:|--:|--:|--:|--:|
| File | Next step, as before | 0.6 / 1.6 / 2.8 | 47 / 70 / 72 / 73 | 17 | 3.4% | 12 MiB |
| File | After 10 ms, **now** | 0.7 / 1.8 / 2.1 | 23 / 35 / 36 / 36 | 43 | 5.7% | 12 MiB |
| File | At once | 0.7 / 2.5 / 4.5 | 12 / 24 / 26 / 29 | 52 | 5.9% | 12 MiB |
| PostgreSQL | Next step, as before | 0.6 / 1.2 / 2.6 | 46 / 69 / 70 / 77 | 17 | 5.6% | 14 MiB |
| PostgreSQL | After 10 ms, **now** | 0.6 / 1.7 / 2.2 | 22 / 34 / 35 / 39 | 44 | 8.8% | 14 MiB |
| PostgreSQL | At once | 0.6 / 1.5 / 4.3 | 12 / 23 / 24 / 35 | 53 | 9.9% | 15 MiB |

Values are the higher of both runs. Processor is the share of one core, for PostgreSQL
without the database itself. Most of the time until confirmation was the wait for the
next step: p50 35 ms before, 11 ms now. Batches had up to 23 changes before and 11 now,
and up to 29 and 17 were unconfirmed. No step took longer than 50 ms.

When the disk stops for two seconds with 32 players building, the slowest step takes
0.3 to 1.3 ms. 256 changes wait, 144 of 1,000 are refused, and 15 ms after the disk is
back everything is stored (file log, three runs).

Repeat with `storage_mixed` and `storage_stall` as above, and for PostgreSQL with
`KELP_LOAD_TEST=storage_mixed tools/postgres_load.sh`.

### PostgreSQL

PostgreSQL 16.13 over a local socket on the same machine, then the file log with the
same build, one run each, other programs active. `wal_sync_method=fsync_writethrough`,
because the default on macOS does not flush the cache of the drive, which Kelp's own
log does. Step goes on, milliseconds, p50 / p95 / p99.

| Building | Step, PostgreSQL | Step, file log | Edit stored, PostgreSQL | Edit stored, file log |
|--:|--:|--:|--:|--:|
| 32 | 0.11 / 0.33 / 0.70 | 0.10 / 0.21 / 0.68 | 10.7 / 11.7 / 12.1 | 11.4 / 12.0 / 13.4 |
| 64 | 0.15 / 0.39 / 2.4 | 0.14 / 0.29 / 0.57 | 10.7 / 13.4 / 26.9 | 11.3 / 11.9 / 12.2 |
| 64, repeated | 0.14 / 0.48 / 0.86 | 0.14 / 0.39 / 1.0 | 10.7 / 12.4 / 61.5 | 11.4 / 113 / 215 |

- No step took longer than 50 ms in these rows. The slowest was 3.3 ms.
- One synced commit: PostgreSQL p50 3.2, p95 5.0, p99 6.5 ms, 300 per second. File log
  3.0, 4.0 and 5.5 ms, 368 per second.
- If the step waits for storage, PostgreSQL takes p50 9 to 11 ms against 6 to 7 ms. That
  still applies to the requests listed as [open](#confirmed-and-open).
- The database was empty and local. A remote one adds its round trips.

Repeat with `tools/postgres_load.sh`.

Not measured: Linux, a remote or large database, the network under this load. Repeat
the file log with
`cargo test --release --lib storage_load -- --ignored --nocapture`, and `storage_log`
for the size of the log.
