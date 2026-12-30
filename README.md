<div align="center">

# Kelp Server

**Persistent worlds, built to survive a crash.**

A multiplayer game server in Rust, built on the [Comfort Framework](https://github.com/YanIanZ/Comfort).

[![Validation](https://github.com/YanIanZ/Kelp/actions/workflows/check.yml/badge.svg?branch=main)](https://github.com/YanIanZ/Kelp/actions/workflows/check.yml)
[![Version](https://img.shields.io/badge/version-0.9.0--dev-2563eb)](CHANGELOG.md)
[![Rust](https://img.shields.io/badge/Rust-1.95%2B-orange)](Cargo.toml)
[![License: A2NC 1.0](https://img.shields.io/badge/license-A2NC--1.0-red)](LICENSE)

- **Repository**: `https://github.com/YanIanZ/Kelp`
- **Version**: `0.9.0-dev`, in development. See the [roadmap](ROADMAP.md).
- **License**: [A2NC 1.0](LICENSE) (source-available)

[Quickstart](#quickstart) · [Architecture](#architecture) · [Performance](#performance) · [Roadmap](#roadmap) · [Documentation](#documentation)

</div>

## Overview

Kelp runs persistent multiplayer worlds with accounts, inventories and an economy. The
server decides everything: clients ask, Kelp checks, stores and only then shows the
result. It runs as one process with a confined helper for the network.

> **Release status:** 0.9.0 is in development and not ready for production. The foundation
> is built and covered by automated tests. No stock client and no independent reviewer has
> confirmed it yet. The [audit](docs/reports/FOUNDATION_AUDIT.md) lists what is missing.

## Capabilities

| Area | Capabilities |
| --- | --- |
| Accounts | Registration, single-use tickets, sessions, logout and bans. Browser logins through the Nemo gateway |
| Worlds | Generated on the first visit, stored, with owners, roles and rights that are always enforced |
| Economy | Items, test credits and purchases in one ledger that recovers after a crash |
| Storage | File log, or PostgreSQL with the `postgres` feature |
| Networking | ENet in a separate helper process, confined by the operating system on Linux and macOS |
| Admission | Limits on connections and login attempts by address |
| Remote access | WireGuard on Linux, for invited players |
| Developer tools | Gameplay toolkit, scripted clients, crash tests, long runs and benchmarks |

Auctions, trades and chat exist behind switches and are off by default. New content is
frozen until 1.0.

## Quickstart

Kelp needs Linux 5.7 or newer on x86-64 or ARM64, or macOS for development. Install Rust
1.95 or newer, Git and a C compiler. The test tools use Python 3.

```sh
git clone https://github.com/YanIanZ/Kelp.git && cd Kelp
cargo build --locked
bash tools/fetch_enet.sh
bash tools/build_transport.sh target/enet target/transport
```

Create a store and start the server:

```sh
# A short path in a private directory outside the checkout. It must not exist yet.
KELP_ROOT="$HOME/kelp-data"
cargo run --locked -- init-accounts "$KELP_ROOT"
cargo run --locked -- loopback "$KELP_ROOT" target/transport/enet_host
```

The server is reachable only from the same machine. Stop it with Ctrl+C, which stores
everything first. To check the build with real UDP clients:

```sh
python3 -B tools/listener_qa.py
```

## Architecture

```mermaid
flowchart TD
    Client["Game clients"] -->|"ENet over UDP"| Helper["Network helper, confined C process"]
    Browser["Browser login"] --> Nemo["Nemo gateway"]
    Nemo -->|"Private Unix socket"| Control["Accounts and sessions"]
    Helper -->|"Pipes"| Listener["Listener and admission"]
    Control --> Listener
    Listener --> Sim["Simulation on Comfort"]
    Listener --> Ledger["Ledger: credits, bags, worlds"]
    Ledger --> Store["File log or PostgreSQL"]
```

| Component | Responsibility |
| --- | --- |
| `native/` | UDP socket, ENet and the sandbox of the helper |
| `src/listener/` | Running server: admission, worlds, ledger, commands and dialogs |
| `src/accounts.rs`, `src/auth.rs`, `src/admission.rs` | Accounts, tickets, sessions and their connections |
| `src/worlds/`, `src/economy/`, `src/dialogs/` and others | Gameplay toolkit used by the listener |
| Comfort | Simulation, movement checks, rate limits and storage primitives |

See [architecture](ARCHITECTURE.md) for the boundaries and the path of a change.

## Performance

These results say nothing about player capacity, which has not been measured. The server
accepts at most 64 connections.

| Measurement | Result |
| --- | ---: |
| Events with three real clients, p99 | 0.2 to 0.4 ms |
| Simulated tick with 100 players, one world, p99 | 69 µs |
| Copying the economy with 50,000 receipts | 3.7 ms |
| Resident memory of a 100 × 60 world | 48.5 KiB |

The simulated tick contains no network, client or disk. In a two-hour run 11 of 584,244
events took over 50 ms on a busy machine, which is
[not explained](docs/reports/REVIEW_0_1.md#long-run).

[Baseline](docs/reports/PERFORMANCE_BASELINE.md) · [Measurement history](docs/reports/PERFORMANCE_HISTORY.md)

## Roadmap

| Version | Milestone | State |
| --- | --- | --- |
| 0.1 to 0.8 | Foundation: networking, logins, storage, worlds, gameplay | Built, covered by automated tests |
| **0.9.0-beta** | **Foundation complete, integration freeze** | **In development, waits for [the owner's decision](docs/reports/FOUNDATION_AUDIT.md#before-090)** |
| 0.9.1-beta | Stock clients, independent review, load and recovery tests | Not started |
| 1.0.0 | First stable release | Planned |

[Full roadmap and release gates](ROADMAP.md)

## Security and deployment

- Game traffic is not encrypted. Other machines can connect only through WireGuard, and
  Kelp refuses to start on any other address.
- Kelp refuses to run with a network helper that is not confined.
- Use synthetic accounts until the release gates have passed.

See the [security policy](SECURITY.md), [deployment](DEPLOYMENT.md) and the
[transport design](docs/engineering/TRANSPORT_SECURITY.md).

## Development

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 -B -m unittest discover -s tools
```

CI runs these checks and the complete server with real clients on Linux x86-64, Linux ARM64
and macOS, also with PostgreSQL. It also checks dependencies, secrets, the oldest supported
compiler and the links in all documents. See [testing](TESTING.md#in-ci).

## Documentation

| Resource | Link |
| --- | --- |
| All documents | [Documentation index](docs/README.md) |
| Building and settings | [Building](BUILDING.md), [configuration](CONFIGURATION.md) |
| Writing gameplay | [Developer handbook](docs/HANDBOOK.md) |
| Architecture | [ARCHITECTURE.md](ARCHITECTURE.md) |
| Tests | [TESTING.md](TESTING.md) |
| Changes | [CHANGELOG.md](CHANGELOG.md) |
| Contributing | [CONTRIBUTING.md](CONTRIBUTING.md) |

## License

Kelp is licensed under the [Apache 2.0 No Claude License (A2NC) 1.0](LICENSE): the terms
of the Apache License 2.0 with an additional restriction on use with Anthropic's Claude
models. It is source-available and not approved by the OSI. The unmodified
[Apache text](LICENSES/Apache-2.0.txt) is included for reference and is not an alternative
license. [NOTICE](NOTICE) lists third-party software and the exception the copyright
holder has granted.

Copyright (c) 2026 YanIanZ and Kelp contributors.
