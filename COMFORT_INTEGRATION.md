# Framework assessment
Use public Comfort main revision 1792ba9. Local candidate branches contain additional changes. Recheck against the lockfile before enabling any adapter.

| Source | Contract | Kelp decision |
|---|---|---|
| comfort-core and engine/runtime.rs | typed identifiers, config, lifecycle, synchronous tick and shutdown | Engine owns world and player state. Inject decoded commands on tick. Never hold locks over I/O |
| comfort-net and security | session queues, Shield, AuthGuardVault, SentinelMetrics | Require separate admission and verified principal mapping for UDP before dispatch. Native TCP framing is internal only |
| adapters/enet/src/lib.rs | CE cookie handshake and ACK window | Incompatible with legacy ENet. Preserve legacy transport in isolation until golden handshake, CRC, compression and reconnect tests pass |
| engine/world.rs | AABB, tiles, collision | Map coordinate units explicitly. Compare door, lock and movement against recorded expectations |
| storage and SQLite/Postgres adapters | bounded workers, ledger and transactions | Validate schema and atomicity across items and currency before adoption. No extra cache planned |
| HTTP and Lua adapters | gateway and capability VM | Rebuild route limits and callback permissions. Verify script compatibility before enabling |
| testkit and loadlab | deterministic runs and synthetic TCP load | Supplement with actual UDP sessions and storage failure tests |
