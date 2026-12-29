# Kelp Server

Game server in Rust on the Comfort Framework. **In development, 0.1.0-dev.** Not released
and not ready for production. No stock client has qualified it yet.

## What it does

- Accounts, one-time tickets, sessions and bans. Logins come through the Nemo gateway.
- Worlds with owners and roles, generated on the first visit and stored.
- Bags, test credits and purchases in one ledger that survives a crash at any point.
- Files or PostgreSQL.
- A separate, confined process for the network, on Linux and macOS.

Auctions, trades and chat exist behind switches. New content is frozen until 1.0.

## Try it

You need Rust, Git and a C compiler, see [building](BUILDING.md).

```sh
cargo test --locked
bash tools/fetch_enet.sh && bash tools/build_transport.sh target/enet target/transport
cargo run --locked -- init-accounts "$ROOT"
cargo run --locked -- loopback "$ROOT" target/transport/enet_host
```

It serves only this machine. Other machines need WireGuard, see
[deployment](DEPLOYMENT.md).

## Read on

| About | |
|---|---|
| State and what is missing | [Audit](docs/reports/FOUNDATION_AUDIT.md), [roadmap](ROADMAP.md) |
| How it is built | [Architecture](ARCHITECTURE.md), [persistence](docs/engineering/PERSISTENCE_STATUS.md), [rights](docs/engineering/PERMISSIONS.md) |
| Running it | [Listener](docs/LISTENER.md), [deployment](DEPLOYMENT.md) |
| Security | [Policy](SECURITY.md), [transport](docs/engineering/TRANSPORT_SECURITY.md), [public connections](docs/engineering/PUBLIC_CONNECTIVITY.md), [logins](docs/AUTH.md) |
| Working on it | [Contributing](CONTRIBUTING.md), [handbook](docs/HANDBOOK.md), [Comfort](COMFORT_INTEGRATION.md), [Nemo](docs/engineering/NEMO_CONTRACT.md) |
| Testing for 0.9.1 | [Package](docs/qa/QUALIFICATION_0_9_1.md) |

Licensed under [A2NC](LICENSE), which incorporates Apache 2.0 with additional restrictions.
