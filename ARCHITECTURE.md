# Kelp architecture

## Current runtime

`src/main.rs` starts ComfortEngine, offers a single-frame replay, and exposes a Unix-only QA listener. Cargo pins Comfort at `1792ba9da7a2272ca5f1b455194c168d6529ed8c`. The listener uses Comfort's lifecycle, tick, spawn, motion and spatial state APIs. Kelp owns the legacy protocol adapter and maps ENet slots to authenticated sessions.

| Boundary | Implementation |
|---|---|
| Legacy wire | `native/enet_host.c` owns the loopback UDP socket, CRC, range coding and ENet peer state. |
| IPC and scheduling | `src/listener.rs` validates framed pipe traffic, services control requests and drives Comfort ticks. |
| Input | `src/protocol.rs` parses directional frames. `src/motion.rs` applies decoded movement through Comfort state. |
| Identity | `src/accounts.rs` stores fresh QA credentials. `src/auth.rs` owns tickets and sessions. `src/admission.rs` binds verified sessions to peers and Comfort players. |
| Ownership | Comfort owns the live player and spatial state. QA has one ephemeral world. |

## Implementation dependencies

- Authorized native client fixtures and a protected login path are prerequisites for public transport acceptance.
- Fresh PostgreSQL accounts, migrations and recovery are prerequisites for durable player and world state.
- Client map framing and Comfort world lifecycle are prerequisites for multiplayer visibility and reconnect.
- Durable world and inventory repositories are prerequisites for atomic pickups, trading and vending.
- Stable authoritative gameplay and transaction telemetry are prerequisites for production moderation and comparable capacity tests.

See [release blockers](docs/BLOCKERS.md) for the evidence required at each boundary.

## Single-world QA lifecycle

After ticket redemption, a native peer can select KELP or its START alias.
Comfort owns the player and interest index. The listener publishes membership
only after constructing the entry bundle. A unique `quit_to_exit` action
removes the player from both structures and resets movement throttling while
retaining the authenticated peer. A later join spawns through Comfort again.
The observer view diffs membership after each event and expiration. Its
64-bit recipient mask applies only to this single world. Multi-world routing
requires partitioning recipients by authoritative world before enabling it.
