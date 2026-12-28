# Validation
Run cargo fmt --check, cargo test --locked and python3 -B tools/test_verify_snapshot.py with SQLite and zstd installed. Replay accepts a 60-byte little-endian type 4 movement packet with optional final zero. The synthetic spawn is (4,5) tiles at 32 pixels per tile. The one-tile displacement cap is for replay only. Verify live units, timing, session binding and movement variants before network use. See PERFORMANCE.md for unmeasured scenarios.

Run `python3 -B -m unittest discover -s tools` for all snapshot and reconciliation checks. Run the [external loopback test](docs/PROTOCOL.md) separately. See [blocker evidence](docs/BLOCKERS.md) for coverage limits.

## Owner QA on macOS

Run `bash tools/qa.sh` from Kelp. Optional arguments override the local ENet
reference root and Nemo checkout. Defaults are `../wureta-review/main` and
`../Nemo`. Requires a Rust toolchain with Clippy and rustfmt, Python 3, a C
compiler, OpenSSL and PostgreSQL 16 tools on PATH. Run as an unprivileged
operator. The suite creates disposable accounts and a private PostgreSQL
cluster. It does not contact public game servers or import old data.

For a separate local database, build with `cargo build --locked --features postgres`.
Apply `migrations/001_fresh.sql` once to an empty kelp_qa database with
`psql -X -v ON_ERROR_STOP=1 -d kelp_qa -f migrations/001_fresh.sql`.
Set PGUSER and KELP_PG_SOCKET to a trusted database role and an absolute
Unix socket directory. The listener still requires a fresh private root
for control.sock. Do not alternate file and database backends for a deployment.
See tools/postgres_qa.sh for the disposable backup and restore procedure.

The synthetic UDP relay drops one large server datagram, reverses the next
two large datagrams and duplicates subsequent client traffic. It requires
the generated catalog to match byte for byte, then checks map entry,
movement, world exit and a second map named REEF.
