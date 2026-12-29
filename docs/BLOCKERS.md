# Kelp release blockers

The evidence column records the baseline at 3645949. Exit tests reflect the current fresh-account decision. No legacy player transfer is required.

| Priority | Existing evidence | Implementation and exit test |
|---|---|---|
| P0 | src/main.rs consumes one decompressed motion sample. Comfort CE and the vendored ENet handshake differ. | Keep legacy transport authoritative. Test both ends on loopback, then validate complete packets at the engine boundary. Require real client traces before cutover. |
| P1 | Replay creates an internal player. No login route. | Bind verified identity to expiring sessions, revoke on disconnect, require explicit privileges and exercise denial paths. |
| P2 | tools/verify_snapshot.py reads SQLite, JSON and WRLD. No importer. | Initialize empty Kelp storage. Rehearse backup and restore with new records. Reject dangling owner, access and escrow references. |
| P3 | docs/INVENTORY.md records preservation decisions. Only motion has a partial replay. | Classify by verified behavior and require fixture parity for each row. |
| P4 | Inventory shape checks alone cannot prove conservation. | Reconcile per-owner balances and item counts. Require atomic debit/credit, retry and crash tests before writes. |
| P5 | [The first measurements](reports/PERFORMANCE_HISTORY.md) cover a legacy decoder only. | Run identical paired workloads with CPU, RSS and latency distributions. No capacity claim from loopback. |

## Evidence added on the feature branch

- P0 passes [local fork loopback](PROTOCOL.md) and application boundary tests. A separate [loopback service](LISTENER.md) supports local ticket admission and movement.
- P1 passes [process-local lifecycle](AUTH.md) tests. Registration, saved credentials and ticket issuance pass local QA. Remote login remains open. Legacy identities and credentials are excluded.
- P2 has optional [legacy offline archive tools](STAGING.md). They do not establish recovery of Kelp storage. Legacy conversion is outside the release gates.
- P3 classifications are in [the preservation matrix](INVENTORY.md). No end-to-end gameplay row passes yet.
- P4 tests a four-worker Comfort in-memory ledger with 32 requests, 16 keys and funds for ten transfers. Ten commits and ten replays conserve the two balances. No item delivery, escrow, crash durability or vending claim.
- P5 compares [coordinate extraction](reports/PERFORMANCE_HISTORY.md). The production workload suite remains open.

## Transport and authentication checkpoint

The offline compatibility tests now exercise directional event validation, a lost fragment, complete ordered map recovery, a one-time Comfort ticket, movement authorization, disconnect and slot reuse. Pending connections and established sessions have separate timeouts. Cross-owner handles and replayed tickets are rejected. See [capture coverage](PROTOCOL.md) and [connection ownership](AUTH.md).

The shipped server command still has no public listener. Native-client runs against Kelp, protected ticket distribution and recovery of fresh Kelp storage are outstanding. Keep the existing service authoritative.

### PR #2 exit criteria and follow-up order

1. Validate the private QA listener with the local ENet fork, including lost fragments, replay rejection, restart and a saved fresh account.
2. M1 needs an authorized target client and a reproducible test environment for handshake, map entry, observer traffic and concurrent reconnects. The independent C client covers the helper protocol only.
3. M2 needs a client-supported protected credential channel, helper filesystem isolation and abuse controls before public exposure.
4. M3 needs an independent PostgreSQL schema and recovery tests for fresh Kelp records.
