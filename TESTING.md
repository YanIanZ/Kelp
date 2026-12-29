# Testing

Run cargo fmt --check, cargo test --locked and python3 -B tools/test_verify_snapshot.py with SQLite and zstd installed. Replay accepts a 60-byte little-endian type 4 movement packet with optional final zero. The synthetic spawn is (4,5) tiles at 32 pixels per tile. The one-tile displacement cap is for replay only. Verify live units, timing, session binding and movement variants before network use. See the [measurements](docs/reports/PERFORMANCE_HISTORY.md) for unmeasured scenarios.

Run `python3 -B -m unittest discover -s tools` for all snapshot and reconciliation checks. Run the [external loopback test](docs/PROTOCOL.md) separately. See [blocker evidence](docs/BLOCKERS.md) for coverage limits.

## Owner QA on macOS

Run `bash tools/qa.sh` from Kelp. Optional arguments override the local ENet
reference root and Nemo checkout. Defaults are `../wureta-review/main` and
`../Nemo`. Requires a Rust toolchain with Clippy and rustfmt, Python 3, a C
compiler, OpenSSL and PostgreSQL 16 tools on PATH. Run as an unprivileged
operator. The suite creates disposable accounts and a private PostgreSQL
cluster. It does not contact public game servers or import old data.

For a separate local database, build with `cargo build --locked --features postgres`.
Apply both migrations once to an empty kelp_qa database with
`psql -X -v ON_ERROR_STOP=1 -d kelp_qa -f migrations/001_fresh.sql -f migrations/002_growid.sql -f migrations/003_checkpoint.sql -f migrations/004_store.sql -f migrations/005_dialogs.sql -f migrations/006_supply.sql`.
Existing Kelp v1 QA databases need only 002. Older names keep the spelling previously stored.
Set PGUSER and KELP_PG_SOCKET to a trusted database role and an absolute
Unix socket directory. The listener still requires a fresh private root
for control.sock. Do not alternate file and database backends for a deployment.
See tools/postgres_qa.sh for the disposable backup and restore procedure.

The synthetic UDP relay drops one large server datagram, reverses the next
two large datagrams and duplicates subsequent client traffic. It requires
the generated catalog to match byte for byte, then checks map entry,
movement, world exit and a second map named REEF.

## Linux capacity and crash tests

Use a disposable workspace and a private network namespace with only
loopback enabled. The ENet helper runs under the operator's identity on
Linux. Keep credentials and production data out of the namespace. The
tests below never need public listeners. Run as an unprivileged account.

```sh
cargo build --locked --release --bin kelp-server --example session_load
bash tools/build_transport.sh "$LEGACY" target/transport
python3 -B tools/enet_scale.py target --maximum 48
bash tools/postgres_recovery.sh
```

The ENet test starts a new account store, generates a credential per
client and redeems a fresh ticket for each batch. Each process waits for
all peer IDs before moving. It checks 30 alternating positions and their
server-assigned owner IDs. The 100 ms pause starts after each response.
Batch timing covers process startup through disconnect. On Linux the test
samples the server's UDP socket memory about every 20 ms. Kernel socket
memory and drops do not measure internal ENet queues. The default maximum
is 16. Run the native observer tests separately with `tools/qa.sh`.

The crash test needs PostgreSQL tools including pgbench. Choose a short
private, disk-backed TMPDIR. It starts a new Unix-socket-only cluster,
applies the fresh schema and commits 2,000 paired position and inventory
updates. It stops only this cluster in immediate mode while a separate
transaction is open. After WAL recovery it checks all rows, totals and
the synthetic world payload. The temporary cluster is removed at exit.
This exercises SQL recovery independently of the game save path.

Admissions in enet_scale.py are spaced 60 ms apart by default. Add
`--burst` to exercise simultaneous admission. A rejected peer fails the
batch. The single-address Shield budgets remain enabled in both modes.
The scale harness enables `KELP_QA_SHIELD_METRICS=1` for the child
listener. It emits aggregate admission and rejection counters on shutdown.
A rejection counter measures requests, so it may differ from client count.

The observer loss regression sets `ENET_QA_DROP_AFTER_SPAWN=1` on the
synthetic observer. It discards one raw datagram after the other player's
spawn, before ENet can acknowledge it. The test requires the discard to
occur and checks the first position before removal. The default QA script
also runs both protocol versions without intentional loss.

For existing QA schemas apply only missing migrations in ascending order through 006.
Listener QA checks the starter snapshot, moves one column, saves, respawns
and restarts before verifying the same account returns to the saved column.
PostgreSQL QA also compares the checkpoint row across dump and restore.

The native listener test inspects and harvests Dirt, checks it on REEF
entry and after restart, then spends it on placement. PostgreSQL QA checks
only the tools remain. Rust tests cover private observer filtering, invalid
coordinates, range, occupancy, protected blocks and failed storage writes.
On a dedicated local client, check the hotbar and Wrench dialog,
then check that harvesting and placing redraw both clients' tiles.

Store QA opens the native catalog, buys five Rock, repeats the same key,
and verifies a single grant and 85 remaining credits after changing worlds,
restarting, and placing a block. PostgreSQL QA checks both stored values.
On an isolated stock client verify all four tabs, the balance, confirmation
and result message, then reopen Store and verify the updated balance.

Listener QA also navigates Bundles and Blocks, edits a dialog and confirms
the History tab and themed receipts after a restart. Rust tests cover WIB
rollover, daily eligibility after reload, invalid form values, receipt limits
and a partial bundle that must leave inventory and credits unchanged.
