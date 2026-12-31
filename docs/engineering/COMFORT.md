# Comfort Framework

This branch uses Comfort 1.8.0-dev.1 at 511cea432f371fb83519cb963d8ba78a016d396b. It is **not
published**, so Cargo on another machine and in CI cannot fetch it. With a checkout of
Comfort that has the commit, fetch it once. Later builds need nothing else:

```sh
GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=url.file:///path/to/comfort.insteadOf \
GIT_CONFIG_VALUE_0=https://github.com/YanIanZ/Comfort.git \
CARGO_NET_GIT_FETCH_WITH_CLI=true cargo fetch
```

What Kelp uses of it is in the [compatibility matrix](../rewrite/COMFORT_COMPATIBILITY.md).
Nemo stays on 418e75ed4737acd5c3f8c304ab103724640cbf5a.

| Source | Contract | Kelp decision |
|---|---|---|
| comfort-core and engine/runtime.rs | typed identifiers, config, lifecycle, synchronous tick and shutdown | Engine owns world and player state. Inject decoded commands on tick. Never hold locks over I/O |
| comfort-net and security | session queues, Shield, AuthGuardVault, SentinelMetrics | Require separate admission and verified principal mapping for UDP before dispatch. Native TCP framing is internal only |
| adapters/enet/src/lib.rs | CE cookie handshake and ACK window | Incompatible with legacy ENet. Preserve legacy transport in isolation until golden handshake, CRC, compression and reconnect tests pass |
| engine/world.rs | AABB, tiles, collision | Map coordinate units explicitly. Compare door, lock and movement against recorded expectations |
| storage and SQLite adapter | bounded workers, ledger and transactions | Validate schema and atomicity across items and currency before adoption. No extra cache planned |
| HTTP and Lua adapters | gateway and capability VM | Rebuild route limits and callback permissions. Verify script compatibility before enabling |
| testkit and loadlab | deterministic runs and synthetic TCP load | Supplement with actual UDP sessions and storage failure tests |
