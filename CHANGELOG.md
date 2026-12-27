# Unreleased 0.1.0-dev
Added Comfort lifecycle, single-frame movement replay, migration inventory and read-only snapshot checks. No data format changes or live migration.

Added offline ENet loopback and event decoding, process-local Comfort authentication, snapshot v1 staging and recovery, account reconciliation, concurrent ledger tests and paired coordinate benchmarks. No live protocol switch or production migration.

Expanded directional decoding and private capture checks. Added authenticated ENet loopback with fragment loss, replay rejection and stale peer isolation.

Added Unix loopback service, a native ENet transport helper, new Kelp account registration and restart tests. Player data transfer is out of scope. Existing account archives remain separate.
