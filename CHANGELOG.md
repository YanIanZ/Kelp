# Unreleased 0.1.0-dev
Added Comfort lifecycle, single-frame movement replay, migration inventory and read-only snapshot checks. No data format changes or live migration.

Added offline ENet loopback and event decoding, process-local Comfort authentication, snapshot v1 staging and recovery, account reconciliation, concurrent ledger tests and paired coordinate benchmarks. No live protocol switch or production migration.

Expanded directional decoding and private capture checks. Added authenticated ENet loopback with fragment loss, replay rejection and stale peer isolation.

Added Unix loopback service, a native ENet transport helper, new Kelp account registration and restart tests. Player data transfer is out of scope. Existing account archives remain separate.

Bound local password workers across request timeouts and added Clippy to PR validation. Documented the current Comfort integration and production acceptance dependencies.

Hardened native helper startup, IPC replies and per-peer send backpressure. Synced QA account directory metadata and covered concurrent registration.

Extended local ENet QA to verify two simultaneously authenticated clients with distinct server-assigned player IDs and movement responses.

Extended native loopback QA with movement, authenticated world exit and
re-entry, and a generated fragmented catalog. Restored normal queue checks
after ENet releases a catalog. Updated admission QA to issue game tickets
before opening gameplay connections.

Added private control v1 with account-wide logout by current refresh token.
The existing Nemo request format remains compatible for operations 1–4.

Pinned Comfort 1792ba9. Routed movement and despawn through Comfort integrity
and lifecycle APIs. Added REEF, separate observer rosters, macOS helper
confinement, a server-side workshop, optional PostgreSQL registration, a
Comfort ledger recovery fixture and an authenticated simulation benchmark.

Added bounded multi-process ENet movement and PostgreSQL crash recovery
tests. Recorded Ubuntu release measurements through 5,000 simulated
sessions and 48 paced ENet clients, including the failed 48-client burst.

Made the first position update reliable for each observer after world entry.
Added a dropped-datagram regression for the spawn, movement and removal sequence.

## World selection QA

Send verified GrowID before every world menu. Add opt-in synthetic ENet handoff and reject replay, expiration and revocation.

## Item delivery and GrowID

Added optional versioned Nemo CDN routing alongside ENet item refresh.
New GrowIDs retain their registered capitalization across login and resume.
Apply migration 002 to Kelp PostgreSQL v1 before starting this build.

## Internal Comfort QA

Pinned Comfort security/1.4-internal at c63b015. Package metadata still reports 1.2.0-rc.1.

## World directory

Fixed the misplaced player count in world selection. Added filter buttons, ranked active worlds, green owned listings and creation with ASCII alphanumeric names.

## Native world generation

Added repeatable rolling terrain, layered stone, soil and caves. Players
spawn separately near the center and use the current terrain on re-entry.

Internal QA advanced to Comfort security/1.4-internal revision 418e75e.

## Entrance and respawn

Added a main exit on a bedrock pedestal, a population notice after spawn,
and rate-limited respawn with reliable same-world position updates.

## Player checkpoints and starter inventory

Added /checkpoint, same-world restore, lava respawn and starter fist and
wrench snapshots. PostgreSQL listeners require migration 003 after 002.

## Native building QA

Fist harvests Dirt and Rock. Wrench inspects nearby tiles. Placement
consumes inventory, preserves backgrounds and updates same-world observers.
Supported stacks persist across world changes and listener restarts.

## Kelp Supply

Added native Store actions, Dirt and Rock packs, a one-time 100-credit QA
allowance and replay rejection. Apply PostgreSQL migration 004 before launch.

## Dialog studio

Added personal in-game panel editing, preview, reset and persisted themes.
Wrench inspection now opens a themed dialog. Apply migration 005.

## Kelp Supply tabs

Added Featured with daily WIB rotation, discounted Blocks, mixed Bundles,
History and themed `/receipts`. Migration 006 adds bounded purchase history.
Local QA reads earlier bag formats and writes KBG2.
