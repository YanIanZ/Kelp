# Testing

All tests use synthetic accounts and temporary directories. None contacts a public game
server or needs data of another server.

## Before every pull request

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 -B -m unittest discover -s tools
```

The snapshot tools need SQLite and zstd.

## With real UDP clients

[Build](BUILDING.md) the server and the network helper first.

| Command | Covers |
| --- | --- |
| `python3 -B tools/listener_qa.py` | Registration, login, item download, worlds, movement, building, store and restart |
| `python3 -B tools/world_qa.py` | Several players, rights, bans and crashes |
| `python3 -B tools/crash_qa.py target/debug/kelp-server target/transport` | Floods, killed processes and SIGTERM |
| `python3 -B tools/retro_qa.py target/transport [RETRO]` | Telemetry: complete, without identities, bags and balances add up |
| `python3 -B tools/check_sandbox.py` | Confinement of the helper on Linux |
| `python3 -B tools/soak.py target/debug/kelp-server target/transport 2` | Three busy players for the given minutes, with measurements |

`tools/tunnel_qa.py` connects two machines with WireGuard and needs root. The
[workflow](.github/workflows/check.yml) shows its setup.

`listener_qa.py` sends its clients through a relay that drops, reverses and repeats packets.
The item download must still match byte for byte.

## In CI

Every pull request, every push to `main` or a version branch, and a weekly run have to pass
all jobs. The job `complete` succeeds only if every other one did.

| Job | Checks |
| --- | --- |
| `offline` | Formatting, Clippy with and without PostgreSQL, tests, API documentation, ENet events |
| `hygiene` | Known vulnerabilities, licenses and sources of dependencies, secrets in the whole history, workflows, scripts, links and the version in documents |
| `minimum-rust` | Rust 1.95, the oldest supported compiler |
| `database` | The server on PostgreSQL, backup, restore and recovery after a crash |
| `macos` | Confinement of the helper, tests, and the server with real clients |
| `server` | On Linux x86-64 and ARM64: sandbox, real clients, crashes, WireGuard and a short run under load |

`python3 -B tools/check_docs.py` checks links and versions without a network. The rules for
dependencies are in [deny.toml](deny.toml).

## Complete suite on macOS

`bash tools/qa.sh` runs all suites, including Nemo and PostgreSQL. It takes the ENet source
and the Nemo checkout as optional arguments, by default `../wureta-review/main` and
`../Nemo`. It needs Clippy, rustfmt, Python 3, a C compiler, OpenSSL and the tools of
PostgreSQL 16. Run it as an ordinary user.

## PostgreSQL

`tools/postgres_qa.sh` creates a private cluster and also rehearses backup and restore. For
a database of your own, build with `cargo build --locked --features postgres` and apply the
migrations once, in order, to an empty `kelp_qa`:

```sh
psql -X -v ON_ERROR_STOP=1 -d kelp_qa \
  -f migrations/001_fresh.sql -f migrations/002_growid.sql \
  -f migrations/003_checkpoint.sql -f migrations/004_store.sql \
  -f migrations/005_dialogs.sql -f migrations/006_supply.sql
```

An existing database needs only the migrations it does not have yet. Set `PGUSER` to a
trusted role and `KELP_PG_SOCKET` to the absolute path of the socket directory. Do not
switch a deployment between files and PostgreSQL.

## Load and recovery

Use a disposable Linux workspace in a network namespace that has only loopback. `$LEGACY`
is the ENet source, for example `target/enet`.

```sh
cargo build --locked --release --bin kelp-server --example session_load
bash tools/build_transport.sh "$LEGACY" target/transport
python3 -B tools/enet_scale.py target --maximum 48
bash tools/postgres_recovery.sh
```

- `enet_scale.py` admits one client every 60 ms, or all at once with `--burst`. Limits by
  address stay on, and one rejected client fails the batch. The time of a batch includes
  starting the clients. The default maximum is 16.
- `postgres_recovery.sh` commits 2,000 paired updates, stops its own cluster in immediate
  mode during an open transaction, and checks every row after recovery. It needs pgbench
  and a short, private `TMPDIR` on a disk. It tests recovery in SQL, not Kelp's own path.

`tools/journal_compat.py` checks the ledger against an older build.

## Test switches

| Variable | Effect |
| --- | --- |
| `KELP_QA_SHIELD_METRICS=1` | Prints admissions and rejections at the end. It counts requests, not clients |
| `ENET_QA_DROP_AFTER_SPAWN=1` | The test client loses the first packet after another player appears |

## What tests do not show

Automated clients prove what is sent and stored, not what a stock client displays. That is
checked by hand with the [client checklist](docs/qa/MANUAL_CLIENT_CHECKLIST.md) in 0.9.1.
The offline `replay` command uses a synthetic starting point and a limit of one tile, and
is no evidence for live movement. See [blockers](docs/BLOCKERS.md).
