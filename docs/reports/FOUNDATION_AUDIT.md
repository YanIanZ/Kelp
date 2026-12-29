# Audit of 0.1.0 to 0.8.0

2026-12-30, branch `feature/toolkit-next` after 3853cd2, including uncommitted work.
This is a **self-review** by the author. The independent review is part of 0.9.1.

## Verdict

The engineering of 0.8.0 is done, apart from measurements on Linux and over hours.
**0.9.0 is not complete**, because of the points at the end.

## One implementation for each responsibility

| Responsibility | Runs in | State |
|---|---|---|
| Storage, recovery | `listener::ledger` | Only one. The old bag files and tables are not read |
| Terrain | `listener::generated` on `worlds::generation` | Only one |
| Dialogs | `listener::studio` on `dialogs` | Only one |
| World lifecycle | `listener::ledger`, `listener::arrivals` | Only one. Created once per name |
| Inventory | `listener::ledger` | Only one. The engine holds a copy that follows it |
| Authentication | `auth`, `accounts` | Only one. Files or PostgreSQL |
| Player sessions | `admission` | Only one. A browser logout does not reach a session after 15 minutes. That needs Nemo |
| Networking | `native/enet_host.c`, `listener::pump` | Only one, loopback only |
| Bans | `Connections::admit` | Only one, always on |
| Permissions | `World::check_action`, called by the ledger | One, but **off by default**. Without `KELP_QA_PERMISSIONS` anyone may build in owned worlds |

## What the simulation still does itself

| Work | Cost | Assessment |
|---|---|---|
| Auctions, offers, trades | Waits for the disk, 3 ms and more | Frozen and off by default |
| Copying the economy every 64 commits | 3.7 ms with 50,000 receipts, grows with them | Reaches a step of 50 ms at roughly 700,000 by calculation. Archive before |
| Publishing a stored world to the engine on entry | 0.15 ms, at most 0.6 ms | Fine |
| Everything for one event, with real clients | At most 3.7 ms in 12 runs of a debug build with up to three clients | Fine at this size, says nothing about many players |

Queues are bounded: 256 changes in a batch, 64 changes for each record, 4 new worlds, 16
name lookups, and one waiting entry, one waiting command, one checkpoint and one dialog
style for each connection or account. A dead worker stops further changes until a
restart. No HTTP call and no direct file access is left in the simulation.

## Names in commands

A command that names somebody is handled once without names and changes nothing. The
names are read by another thread, then the command is handled again, but only if the
connection, account, player and world are still the same. After five seconds the player
is told that names cannot be looked up. That differs from "no player with this name", so
a failing store is not mistaken for a missing account. Reading three names took 0.7 ms
at p50 and up to 1.8 ms. It now costs the simulation 0.007 ms and at most 0.15 ms.

## Other findings

| Area | State |
|---|---|
| Comfort | e1d92ab is published on a branch, not released |
| Nemo | Release checks work. Remembered login is only in `Nemo-resume`, see [divergence](NEMO_DIVERGENCE.md) |
| Movement | At most one tile for each step, so 20 tiles a second, however much is sent and also after a pause. That is generous, and flying is not detected. Kelp prints the fastest movement it accepted |
| Memory | 10 to 15 MiB in short runs. No long run yet |
| Helper isolation | macOS sandbox tested. Linux has none |
| CI | Passes on Linux since fdda0fc, without the UDP and PostgreSQL checks |

## Before 0.9.0

1. Done: CI passes with the published Comfort.
2. The owner decides whether permissions are on by default. An owned world that anyone
   can change should not enter an integration freeze.
3. `Nemo-resume` is merged into `Nemo-delivery`, and logout works after 15 minutes.
4. A lower speed limit needs the speed of stock clients. It is left to 0.9.1, where Kelp
   reports `across`, `up` and `down` in tiles per second. A guess could hold back honest
   players.
5. A Linux sandbox for the helper, or a decision that production runs elsewhere.
6. A run of several hours, for memory and the journal.
