# Kelp architecture

## Current runtime

`src/main.rs` starts ComfortEngine, offers a single-frame replay, and exposes a Unix-only QA listener. Cargo pins Comfort at `566315eca53d4bde613d9a80e61244609e2c4ca6`. The listener uses Comfort's lifecycle, tick, spawn, motion and spatial state APIs. Kelp owns the legacy protocol adapter and maps ENet slots to authenticated sessions.

| Boundary | Implementation |
|---|---|
| Legacy wire | `native/enet_host.c` owns the loopback UDP socket, CRC, range coding and ENet peer state. |
| IPC and scheduling | `src/listener.rs` validates framed pipe traffic, services control requests and drives Comfort ticks. |
| Input | `src/protocol.rs` parses directional frames. `src/motion.rs` applies decoded movement through Comfort state. |
| Identity | `src/accounts.rs` stores fresh QA credentials. `src/auth.rs` owns tickets and sessions. `src/admission.rs` binds verified sessions to peers and Comfort players. |
| Ownership | Comfort owns the live player and spatial state. QA has two ephemeral worlds. |

## Implementation dependencies

- Authorized native client fixtures and a protected login path are prerequisites for public transport acceptance.
- Fresh PostgreSQL accounts, migrations and recovery are prerequisites for durable player and world state.
- Client map framing and Comfort world lifecycle are prerequisites for multiplayer visibility and reconnect.
- Durable world and inventory repositories are prerequisites for atomic pickups, trading and vending.
- Stable authoritative gameplay and transaction telemetry are prerequisites for production moderation and comparable capacity tests.

See [release blockers](docs/BLOCKERS.md) for the evidence required at each boundary.

## QA world lifecycle

After ticket redemption, a native peer can select KELP (also START) or REEF.
Comfort owns the player and interest index. The listener publishes membership
only after constructing the entry bundle. A unique `quit_to_exit` action
removes the player from both structures and resets movement throttling while
retaining the authenticated peer. A later join spawns through Comfort again.
The observer view diffs membership after each event and expiration. Its
64-bit recipient mask is computed independently for each world. Movement
uses Comfort move_intent with one sequence per simulation tick. Disconnect
and world exit use despawn_player to release interest and integrity state.

## Storage and gameplay

The login worker uses a single account backend for the lifetime of a listener.
Files are the default. With the postgres feature and KELP_PG_SOCKET, a
local Unix connection to kelp_qa uses a single statement for registration
and creation of the player row. Connection failure prevents startup.
Comfort PostgresStorage owns receipts, audit entries and balances in the
database exercise. Player coordinates, world snapshot and inventory tables
are schema foundations. Live terrain snapshots remain disconnected. The listener
persists the four supported inventory items.

Admission::edit_tile validates the session and enforces one attempt per tick.
The REEF workshop stages changes in a cloned Comfort inventory before
committing the tile. The original brick is available in service tests only.
Exposing it requires item registration, authorized client definitions,
observer updates and durable recovery.

## World selection QA

Nemo handles browser login. In native loopback QA with KELP_QA_HANDOFF=1, Kelp consumes the game ticket, detaches the Comfort grant and sends SetHasGrowID plus OnSendToServer. A second connection presents protocol, user and token in that order. Kelp consumes the random pair, rotates the grant and sends acceptance, identity and menu. No new control operation is involved.

## Catalog and registered names

Kelp announces the item checksum, optional Nemo host and versioned cache
prefix during logon. Nemo serves the corresponding HTTPS snapshot. Kelp
also handles ENet refresh requests from its in-memory snapshot.

The account index uses lowercase ASCII. Registration preserves display
spelling in the file record or PostgreSQL display_name column. Both direct
login and browser resume load the stored spelling for the menu and spawn.

## World directory

The listener directory records the verified creator account after successful spawn. It derives occupancy from Comfort players each time the menu opens. Observer rosters follow active world IDs and are removed after the last player leaves. The directory is bounded and process-local.

## Terrain and spawn

Kelp generates tiles once per new native world through Comfort's tile API.
Comfort owns collisions, membership and movement. Native positions use
32 pixels per tile with a vertical offset to align avatar feet. The same
conversion applies to local spawn, observers and authoritative movement.

## Wureta world and player comparison

The read-only Wureta references are src/world/world.rs, src/server/player/presence.rs,
src/server/player/player_cmds.rs and src/server/blocks/block_doors_ports_door.rs.
Wureta defaults to 100 by 60 tiles, randomized door placement, six bottom
bedrock rows, a deep lava band and checkpoint-aware respawn. Both servers
accept 1–24 ASCII alphanumeric world names. Kelp keeps 128 by 64 tiles,
seeded caverns and a central entrance with two bottom bedrock layers.
Kelp uses Comfort teleportation to update the player and spatial index
together. Observer delivery is restricted to the player's world.

## Player return point

Comfort owns the live inventory. Entry grants missing single-stack tools
18 and 32 and sends a bounded type 9 snapshot before the local spawn.
Movement checks both feet for lava. Manual and hazard respawn share
Comfort teleportation. Explicit checkpoints store world name, column and
floor by account via local file replacement or PostgreSQL migration 003.
They do not persist world contents, general inventory or continuous movement.

## Native tool edits

The listener handles type 3 requests after Shield and session admission.
It stages the next Comfort inventory, saves the supported stacks in one
PostgreSQL statement or private file replacement, then applies the tile
and inventory before processing another event. The actor receives a type 5
tile update and type 9 inventory snapshot. Same-world peers receive only
the tile. The isolated REEF workshop still uses its own item definition.

Durability covers the account inventory only. A restart regenerates terrain,
including harvested resources, and removes placed blocks. The inventory and
world do not share a durable transaction. Keep this mode outside any economy.

## In-world Store

Kelp Supply maps native store and buy actions to server-defined packs.
The handler stages a Comfort inventory copy and publishes it after saving.
It uses a non-transferable test allowance independent of the Comfort ledger.
PostgreSQL migration 004 adds a bounded player allowance. A single SQL
statement checks the expected balance and writes debit and inventory.
Migration 006 stores the last claimed WIB day and five four-byte receipts
in the same update. Local QA stores this record, balance and stacks
together via atomic KBG2 file replacement. KBG1 balances are preserved. Legacy stack files start with the default allowance on first
read. Back up the whole account directory before upgrading. Older binaries
cannot read upgraded bags. One runtime owns the store.

The dialog module renders typed panels and manages one preview per peer.
Account settings live in a private file or a bounded PostgreSQL player field added by migration 005.
The editor uses a fixed readable palette even if the saved theme has low contrast.

## Developer toolkit

Reusable gameplay modules live beside the listener and are described in
[their own document](docs/engineering/ARCHITECTURE.md). The listener keeps its
terrain, dialogs and store until each is replaced and checked on a stock client.
