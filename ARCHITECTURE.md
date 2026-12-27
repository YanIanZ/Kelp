# Kelp architecture

## Current runtime

`src/main.rs` starts ComfortEngine, offers a single-frame replay, and exposes a Unix-only QA listener. Cargo pins Comfort at `14b15264301b8e79d8c22a4cdcb5ae3de5be501f`. The listener uses Comfort's lifecycle, tick, spawn, motion and spatial state APIs. Kelp owns the legacy protocol adapter and maps ENet slots to authenticated sessions.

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
