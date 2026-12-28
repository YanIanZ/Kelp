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
