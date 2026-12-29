# Packet baseline
Run sh tools/benchmark.sh /path/to/src/net/proto.rs against the audited game tree. Rust 1.99 -O, five million synthetic zero motion headers in five batches. Legacy unpack took 5.15, 7.14, 9.24, 10.02 and 54.89 ns per packet. High variance precludes speed claims. This excludes transport and validation. Before release repeat paired runs on an isolated host with representative frames. Record idle CPU/RSS, connection churn, tick and movement p99, cold/warm world loads, inventory throughput and concurrent transfer durability at identical populations.

## Paired movement coordinate extraction

From the Kelp root, run `python3 tools/paired.py /trusted/path/to/src/net/proto.rs`. This executes extracted Rust source. Supply only reviewed code. The script compiles both decoder functions together with rustc -O and links the locked development Comfort library. It checks agreement on 256 synthetic 60-byte frames, warms each path for one million iterations, then alternates execution order each round. Every cell is elapsed nanoseconds per frame over one million iterations.

Apple M2, arm64 macOS, rustc 1.99.0. Combined harness SHA-256 `5cf9613c02ffde4523e77be2931c57fe1c9f2ea0fd3a0cdff9cb21d83bb63478`.

| Round | Legacy | Kelp |
|---|---:|---:|
| 1 | 0.586 | 1.597 |
| 2 | 0.734 | 1.603 |
| 3 | 0.624 | 1.561 |
| 4 | 0.585 | 1.617 |
| 5 | 0.585 | 1.685 |
| 6 | 0.586 | 1.578 |

Both paths return tile coordinates. Legacy receives the body after slicing off the message type. Kelp also validates the frame and finite velocity. Kelp took longer in all six rounds. The optimizer can eliminate unused legacy fields, unlike the full-struct baseline above. Hot-cache throughput on valid frames excludes errors, transport, login, state mutation, scheduling and persistence. These measurements cannot establish server capacity or client parity.

A second run on the shared host returned legacy/Kelp pairs in ns of 1.986/4.892, 1.542/2.827, 1.339/4.599, 5.117/2.915, 2.820/6.114 and 1.938/6.285. Variance is material. Neither run includes the new event boundary check in apply.

## Authenticated simulation baseline on Comfort 1792ba9

Run `cargo build --locked --example session_load`, then
`/usr/bin/time -l target/debug/examples/session_load 100` on macOS.
Each synthetic account passes Argon2 verification and ticket redemption.
The test applies 200 ticks of alternating moves through Comfort move_intent,
checks the player count each tick and verifies cleanup. It runs in process
without ENet, observer fanout, the transport Shield checks or storage.
Timing includes contention from other jobs on this host. These are debug runs.

| Sessions | Login ms | Tick p50 / p95 / p99 ms | Moves/s | Peak RSS bytes | User / system seconds |
|---:|---:|---:|---:|---:|---:|
| 100 | 7175 | 2.09 / 5.46 / 8.43 | 38240 | 24018944 | 4.39 / 0.13 |
| 500 | 90195 | 22.67 / 92.18 / 131.46 | 15550 | 25182208 | 22.21 / 0.68 |

The 500-session p99 exceeds 50 ms at 20 Hz. Repeat in an isolated optimized
environment before increasing to 1000 and 5000. Measure network queues,
storage latency and actual concurrent clients separately. The QA host
still has 64 slots. No transport capacity claim follows from these runs.

## Ubuntu release measurements

Tested Kelp ff3a150 with additional harnesses through ee2a3fb, Comfort 1792ba9, Nemo 2a307d1 and the ENet reference
from 3e0badb on a shared Ubuntu 22.04 x86-64 VPS, 16 logical CPUs, 31 GiB
RAM, Rust 1.101.0. A private network namespace exposed loopback only.
Other builds ran concurrently. Each tier below is one optimized run.
No authentication parameters or listener limits were changed.

### In-process simulation

200 ticks per tier, 50 players per world. The login column measures
sequential authentication and spawn before the timed ticks. CPU seconds
and maximum RSS cover the entire process including password verification.

| Sessions | Login s | Tick p50 / p95 / p99 ms | Moves/s | Peak RSS KiB | CPU user / sys s |
|---:|---:|---:|---:|---:|---:|
| 100 | 4.367 | 0.118 / 0.186 / 0.347 | 766499 | 100376 | 4.35 / 0.13 |
| 500 | 22.294 | 1.006 / 1.487 / 4.274 | 486860 | 100424 | 22.41 / 0.17 |
| 1000 | 44.807 | 1.354 / 2.424 / 5.837 | 636951 | 100360 | 45.07 / 0.14 |
| 5000 | 223.770 | 10.667 / 16.584 / 17.199 | 419987 | 100408 | 226.05 / 0.18 |

All four p99 measurements stayed below 50 ms. These short runs exclude
network traffic, observer fanout and live storage. They do not establish
5,000 simultaneous network connections or a sustained service level.

### Independent ENet processes

Each synthetic client checked its own server-issued ID and 30 accepted
positions after a shared spawn barrier. Tickets were issued sequentially.
The admission interval was 60 ms. Batch time includes admission, the
movement barrier, intentional 100 ms pauses and disconnect. Socket readings
are sampled kernel memory, so short peaks can be missed.

| Clients | Login s | Batch s | Confirmed moves | Moves/s | Sampled UDP TX / RX peak bytes | Socket drops |
|---:|---:|---:|---:|---:|---:|---:|
| 2 | 0.350 | 3.067 | 60 | 19.6 | 0 / 768 | 0 |
| 16 | 2.498 | 4.059 | 480 | 118.3 | 0 / 12288 | 0 |
| 32 | 5.073 | 5.015 | 960 | 191.4 | 768 / 3072 | 0 |
| 48 | 7.511 | 5.969 | 1440 | 241.2 | 768 / 17664 | 0 |

In a separate burst run 2, 16 and 32 clients passed. At 48 the barrier
failed because some peers disconnected before spawn. A repeat with aggregate Shield counters
reported 31 per-IP rejections and zero subnet, global and session rejections.
These are rejected requests on the shared loopback address. They do not
measure distinct users. The repeat with 60 ms spacing accepted all four
batches without Shield rejections or observed socket drops. The 64-slot limit remains.
Full native roster coverage is still a two-client fixture.

### PostgreSQL 14.25

Four pgbench clients committed 2,000 transactions against 100 generated
players on a private disk-backed cluster. Each transaction updated one
position and the corresponding inventory quantity. The repeat run measured
3,543.7 transactions/s with p50/p95/p99 of 0.856/2.001/4.338 ms.
An immediate database shutdown interrupted a separate uncommitted update.
After recovery all paired rows, totals and the world marker matched.
The separate Comfort ledger fixture also verified retry and restore.

### Direct Ubuntu host retest

The listener and gateway bound ephemeral IPv4 loopback ports in the host
network namespace. The ENet helper retained a private filesystem and PID
namespace. With 60 ms admission spacing, 2, 16, 32 and 48 client batches
passed. At 48 clients the release listener verified 1,440 movements in
5.971 s after 7.477 s of ticket issuance. The socket reported zero drops.
All Shield rejection counters stayed at zero across the four batches.

The separate PostgreSQL-enabled listener passed Nemo 228 and 230 with
a synthetic 128 KiB catalog. The pre-fix observer failed when a datagram
was discarded after spawn. The repaired helper passed the same test on
Ubuntu and twice from macOS through an SSH relay using protocol 230.
The relay carried UDP payloads over an ordered stream. Public UDP and
Internet-facing TLS routing remain untested.
