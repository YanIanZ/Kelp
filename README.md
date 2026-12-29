# Kelp Server

[![Validation](https://github.com/YanIanZ/Kelp/actions/workflows/check.yml/badge.svg?branch=main)](https://github.com/YanIanZ/Kelp/actions/workflows/check.yml)
[![License: A2NC 1.0](https://img.shields.io/badge/license-A2NC_1.0-2f6f5e)](LICENSE)
[![Status: in development](https://img.shields.io/badge/status-0.1.0--dev-b7791f)](ROADMAP.md)

Kelp is a multiplayer game server in Rust, built on the
[Comfort Framework](https://github.com/YanIanZ/Comfort). It keeps accounts, worlds,
inventories and purchases consistent, also when the process is killed in the middle of a
change.

> **Status: 0.1.0-dev.** Not released and not ready for production. Automated tests cover
> the foundation. No stock client and no independent reviewer has confirmed it yet. See
> the [roadmap](ROADMAP.md).

## Features

| Area | What Kelp does |
|---|---|
| Accounts | Registration, one-time tickets, sessions, logout and bans. Browser logins come through the Nemo gateway |
| Worlds | Generated on the first visit, stored, with owners and roles that are always enforced |
| Economy | Items, test credits and purchases in one ledger that recovers after a crash |
| Storage | Files, or accounts in PostgreSQL |
| Networking | A separate helper process, confined by the operating system on Linux and macOS |
| Admission | Limits on connections and login attempts by address |

Auctions, trades and chat exist behind switches. New content is frozen until 1.0.

## Requirements

- Linux 5.7 or newer on x86-64 or ARM64, or macOS for development
- Rust 1.95 or newer, Git and a C compiler
- Python 3 for the test tools
- PostgreSQL 16, only for the optional database backend

## Quick start

```sh
git clone https://github.com/YanIanZ/Kelp.git && cd Kelp
cargo build --locked
bash tools/fetch_enet.sh
bash tools/build_transport.sh target/enet target/transport

# A short path in a private directory outside the checkout. It must not exist yet.
KELP_ROOT="$HOME/kelp-data"
cargo run --locked -- init-accounts "$KELP_ROOT"
cargo run --locked -- loopback "$KELP_ROOT" target/transport/enet_host
```

This server is reachable only from the same machine. Stop it with Ctrl+C, which stores
everything first. Other machines need WireGuard, see [deployment](DEPLOYMENT.md).

To check a build with real UDP clients:

```sh
cargo test --locked
python3 -B tools/listener_qa.py
```

## Documentation

The [documentation index](docs/README.md) lists everything. The most useful entry points:

| I want to | Read |
|---|---|
| Build or run Kelp | [Building](BUILDING.md), [configuration](CONFIGURATION.md), [deployment](DEPLOYMENT.md) |
| Understand the design | [Architecture](ARCHITECTURE.md) |
| Write gameplay | [Developer handbook](docs/HANDBOOK.md) |
| Know what is missing | [Audit](docs/reports/FOUNDATION_AUDIT.md), [roadmap](ROADMAP.md) |
| Contribute | [Contributing](CONTRIBUTING.md), [testing](TESTING.md) |
| Report a vulnerability | [Security policy](SECURITY.md) |

## License

Kelp is licensed under the [Apache 2.0 No Claude License (A2NC) 1.0](LICENSE): the terms
of the Apache License 2.0 with an additional restriction on use with Anthropic's Claude
models. It is source-available and not approved by the OSI. The unmodified
[Apache text](LICENSES/Apache-2.0.txt) is included for reference and is not an alternative
license. [NOTICE](NOTICE) lists third-party software and the exception the copyright
holder has granted.

Copyright (c) 2026 YanIanZ and Kelp contributors.
