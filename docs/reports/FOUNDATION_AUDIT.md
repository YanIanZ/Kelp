# Audit of 0.1.0 to 0.8.0

2026-12-29, branch `feature/toolkit-next` after a78cd74, including uncommitted work.
This is a **self-review** by the author. The independent review is part of 0.9.1.

## Verdict

**0.9.0 is not complete.** The storage part of 0.8.0 is built and tested. The open
points below keep the foundation from being called finished.

| Area | State | Evidence or gap |
|---|---|---|
| Architecture | Done | The simulation owns memory, other threads own the disk. The old paths without `KELP_QA_STORAGE` are still the default and duplicate storage, terrain and dialogs |
| Comfort | Blocked | 566315e is not published. Clean builds and CI fail |
| Nemo | Partly | Release checks work. Remembered login is only in `Nemo-resume`, see [divergence](NEMO_DIVERGENCE.md) |
| Authentication, sessions | Partly | Sessions extend during play. A browser logout does not reach a session after 15 minutes. That needs Nemo |
| Bans | Done | One check where tickets are issued. Counts once stored |
| Networking | Done for loopback | UDP checks with loss and reordering. No public listener, no stock client |
| Storage, recovery | Done | [Persistence](../engineering/PERSISTENCE_STATUS.md). Linux and a remote database not measured |
| Worlds, generation | Done | Created beside the simulation, once per name |
| Permissions | Done | Revocation counts at once, a lost grant takes its consequences along |
| Movement | Partly | Limits apply to each sample, not to speed over time |
| Inventory, synchronization | Done for four items | Clients see changes only once stored |
| Resource limits | Done | Batches 256 changes, 4 worlds at once, one waiting entry per connection, 64 changes per record |
| Memory | Partly | 10 to 15 MiB in short runs. Receipts and worlds stay in memory, no long run yet |
| Shutdown | Done | Pending writes are finished first. Tested with writes on the way |
| CI | Blocked | By Comfort. Runs on Linux without the UDP and PostgreSQL checks |
| Helper isolation | Partly | macOS sandbox tested. Linux has none |
| Independent review | Not started | 0.9.1 |

## Operations that still wait within a step

| Operation | Why it remains |
|---|---|
| Auctions, offers, trades | Frozen, off by default |
| Looking up a name typed in a command, and names in `/world`, `/friends`, `/reports` | Reads one account. Needs a cache of names |
| Bags without `KELP_QA_STORAGE` | The old default path. Goes away once the toolkit path is the default |

## Before 0.9.0

1. Comfort 566315e or a successor is published and CI passes.
2. Names are looked up beside the simulation.
3. The owner decides whether the toolkit paths become the default. Two storage paths
   should not enter an integration freeze.
4. `Nemo-resume` is merged into `Nemo-delivery`, and logout works after 15 minutes.
5. A speed limit over time, or a decision to leave it to 0.9.x.
6. A Linux sandbox for the helper, or a decision that production runs elsewhere.
7. A run of several hours, for memory and the journal.
