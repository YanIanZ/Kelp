# Framework assessment
This branch uses the unreleased 1.6 development at 566315eca53d4bde613d9a80e61244609e2c4ca6,
branch engineering/post-1.5-development of the local comfort-next clone. Read the
[storage warning](docs/reports/COMPATIBILITY_AUDIT.md) before opening existing data.
Nemo stays on 418e75ed4737acd5c3f8c304ab103724640cbf5a. On a new machine with a trusted local clone
containing the commit, point Git at that clone for this fetch only.

```sh
GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0="url.file://$COMFORT_ROOT.insteadOf" \
GIT_CONFIG_VALUE_0=https://github.com/YanIanZ/Comfort.git \
CARGO_NET_GIT_FETCH_WITH_CLI=true cargo fetch --locked
```

Set COMFORT_ROOT to the absolute clone path. Repeat inside each project.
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
