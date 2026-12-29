# Framework assessment
This branch uses the unreleased Comfort 1.6 runtime at 1c00bbb3b4d3ccb99c190322af37a8a7ef8ff612,
published on the branch `engineering/v1.6-runtime` of `YanIanZ/Comfort`. It is not a
release. Cargo fetches it without further setup. Read the
[storage warning](docs/reports/COMPATIBILITY_AUDIT.md) before opening existing data.
Nemo stays on 418e75ed4737acd5c3f8c304ab103724640cbf5a.

The previous tested public baseline was 1792ba9.

| Source | Contract | Kelp decision |
|---|---|---|
| comfort-core and engine/runtime.rs | typed identifiers, config, lifecycle, synchronous tick and shutdown | Engine owns world and player state. Inject decoded commands on tick. Never hold locks over I/O |
| comfort-net and security | session queues, Shield, AuthGuardVault, SentinelMetrics | Require separate admission and verified principal mapping for UDP before dispatch. Native TCP framing is internal only |
| adapters/enet/src/lib.rs | CE cookie handshake and ACK window | Incompatible with legacy ENet. Preserve legacy transport in isolation until golden handshake, CRC, compression and reconnect tests pass |
| engine/world.rs | AABB, tiles, collision | Map coordinate units explicitly. Compare door, lock and movement against recorded expectations |
| storage and SQLite/Postgres adapters | bounded workers, ledger and transactions | Validate schema and atomicity across items and currency before adoption. No extra cache planned |
| HTTP and Lua adapters | gateway and capability VM | Rebuild route limits and callback permissions. Verify script compatibility before enabling |
| testkit and loadlab | deterministic runs and synthetic TCP load | Supplement with actual UDP sessions and storage failure tests |
