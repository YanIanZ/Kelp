# Architecture

How the running server works, on 0.9.0-beta. The gameplay modules have
[their own document](docs/engineering/ARCHITECTURE.md).

## Processes

| Process | Work | Rights |
| --- | --- | --- |
| Kelp | Accounts, sessions, simulation, storage | An ordinary user account |
| Network helper, `native/enet_host.c` | UDP socket, ENet state, checksums | Confined by seccomp on Linux and `native/helper.sb` on macOS |
| Nemo, optional | HTTPS, browser logins, item downloads | Talks to Kelp through a private Unix socket |

The helper is written in C and reads packets of strangers, so it has no access to accounts
or files. Kelp starts it and refuses to run if it is not confined. The two exchange framed
messages through pipes and must be built from the same revision.

## Modules

| Module | Responsibility |
| --- | --- |
| `src/listener.rs` | Reads the helper, serves the control socket, drives the simulation |
| `src/protocol.rs`, `src/motion.rs` | Decode packets, apply movement through Comfort |
| `src/accounts.rs` | Accounts in files |
| `src/auth.rs`, `src/admission.rs` | Tickets and sessions, and the connection each belongs to |
| `listener::door`, `listener::exposure` | Limits by address, and which networks are allowed |
| `listener::ledger` | The only store of credits, bags and worlds |
| `listener::generated`, `listener::terrain` | Terrain of new worlds, and where players can stand |
| `listener::hub`, `listener::studio`, `listener::shop` | Commands, dialogs and the store |

Comfort owns live players, positions, movement checks and the spatial index. The pinned
revision is in `Cargo.toml`, the reasons are in [Comfort](docs/engineering/COMFORT.md).

## Path of a change

1. The helper passes on a complete packet with the number of its connection.
2. Admission finds the authenticated player. Names, owners and prices sent by the client
   are never trusted.
3. The change is checked against rights, range, inventory and balance.
4. The ledger applies it in memory and writes one journal entry beside the simulation.
5. Players see the result after the entry is stored.

A failed write is taken back, or all changes are refused if the result cannot be known. See
[persistence](docs/engineering/PERSISTENCE_STATUS.md).

## Logins

A login by password or browser yields a ticket that works once and for two minutes. The
connection exchanges it for a session that never leaves the server. Sessions are extended
while a player is connected. Logout, a ban or a new login ends them. See
[logins](docs/AUTH.md).

## Stored data

| Data | Place |
| --- | --- |
| Credits, bags, receipts, worlds, owners, rights | Ledger: `database/kelp.redb` in the account directory |
| Accounts, checkpoints, dialog styles | One private file each |
| Sessions, tickets, positions | Memory only. A restart ends all sessions |

The database is embedded. No other server is needed. If it is missing although there was
one, the start stops instead of creating an empty one. Worlds can leave and enter a stopped
server as [`.kwrld` files](docs/rewrite/KWRLD.md), which are copies and never count.

## Networks

Without configuration Kelp listens on `127.0.0.1`. Other machines can connect only through
a WireGuard interface on Linux, because clients send login tickets unencrypted. See
[transport](docs/engineering/TRANSPORT_SECURITY.md).

## Known limits

- One process, at most 64 connections.
- Movement is limited to one tile for each step. Flying is not detected.
- Auctions, offers and trades still wait for the disk. They are off by default.
- The economy is one value in memory and keeps every receipt.

The [audit](docs/reports/FOUNDATION_AUDIT.md) has the complete list, and
[blockers](docs/BLOCKERS.md) the evidence a release needs.
