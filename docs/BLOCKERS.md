# Blocker assessment at 3645949

| Priority | Existing evidence | Implementation and exit test |
|---|---|---|
| P0 | src/main.rs consumes one decompressed motion sample. Comfort CE and the vendored ENet handshake differ. | Keep legacy transport authoritative. Test both ends on loopback, then validate complete packets at the engine boundary. Require real client traces before cutover. |
| P1 | Replay creates an internal player. No login route. | Bind verified identity to expiring sessions, revoke on disconnect, require explicit privileges and exercise denial paths. |
| P2 | tools/verify_snapshot.py reads SQLite, JSON and WRLD. No importer. | Export a versioned immutable staging copy and compare it. Verify PostgreSQL independently before conversion. |
| P3 | docs/INVENTORY.md records preservation decisions. Only motion has a partial replay. | Classify by verified behavior and require fixture parity for each row. |
| P4 | Inventory shape checks alone cannot prove conservation. | Reconcile per-owner balances and item counts. Require atomic debit/credit, retry and crash tests before writes. |
| P5 | PERFORMANCE.md measures a legacy decoder only. | Run identical paired workloads with CPU, RSS and latency distributions. No capacity claim from loopback. |

## Evidence added on the feature branch

- P0 passes [local fork loopback](PROTOCOL.md) and application boundary tests. No replacement listener.
- P1 passes [process-local lifecycle](AUTH.md) tests. Legacy ltoken issuance and identity import are separate open dependencies.
- P2 supports [versioned offline export and restore](STAGING.md). No schema conversion or production restore.
- P3 classifications are in [the preservation matrix](INVENTORY.md). No end-to-end gameplay row passes yet.
- P4 tests a four-worker Comfort in-memory ledger with 32 requests, 16 keys and funds for ten transfers. Ten commits and ten replays conserve the two balances. No item delivery, escrow, crash durability or vending claim.
- P5 compares [coordinate extraction](../PERFORMANCE.md). The production workload suite remains open.

## Transport and authentication checkpoint

The offline compatibility tests now exercise directional event validation, a lost fragment, complete ordered map recovery, a one-time Comfort ticket, movement authorization, disconnect and slot reuse. Pending connections and established sessions have separate timeouts. Cross-owner handles and replayed tickets are rejected. See [capture coverage](PROTOCOL.md) and [connection ownership](AUTH.md).

The shipped server command still has no public listener. Native-client runs against Kelp, protected ticket distribution and production data conversion are outstanding. Keep the existing service authoritative.
