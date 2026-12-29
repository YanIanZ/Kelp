# Performance baseline

Measured on 2026-12-29 with `cargo run --release -- dev benchmark` on an Apple M2
with 8 threads, 16 GiB and macOS 27.0.1, compiled with Rust 1.99. Other programs
were running (load average about 27), so treat p99 and maximum as pessimistic.
Across three runs p50 differed by at most 8% in 30 of 33 rows and by up to 20%
in the shortest ones. The table is the second run. Percentiles are
nearest rank, and very short operations are averaged over a batch per sample.

These numbers cover the toolkit in one process. They include no network, client or
disk and do not support any claim about player capacity.

| Operation | samples | p50 | p95 | p99 | max |
|---|--:|--:|--:|--:|--:|
| generate 50x30, all presets | 160 | 39.4 µs | 111.7 µs | 159.0 µs | 170.7 µs |
| encode snapshot 50x30 | 200 | 5792 ns | 7458 ns | 7834 ns | 7875 ns |
| load snapshot 50x30 | 200 | 5708 ns | 6083 ns | 6167 ns | 6375 ns |
| generate 100x60, all presets | 160 | 99.8 µs | 653.4 µs | 719.0 µs | 748.6 µs |
| encode snapshot 100x60 | 200 | 17.5 µs | 18.2 µs | 22.0 µs | 25.5 µs |
| load snapshot 100x60 | 200 | 13.8 µs | 14.7 µs | 19.0 µs | 19.0 µs |
| generate 200x120, all presets | 160 | 316.6 µs | 3185.5 µs | 3273.4 µs | 3292.6 µs |
| encode snapshot 200x120 | 200 | 70.8 µs | 85.9 µs | 111.6 µs | 191.3 µs |
| load snapshot 200x120 | 200 | 45.4 µs | 51.4 µs | 79.5 µs | 162.9 µs |
| generate 500x300, all presets | 48 | 1734.8 µs | 22.6 ms | 23.0 ms | 23.0 ms |
| encode snapshot 500x300 | 200 | 429.8 µs | 446.9 µs | 451.8 µs | 455.8 µs |
| load snapshot 500x300 | 200 | 311.0 µs | 328.0 µs | 334.5 µs | 431.5 µs |
| edit 97 tiles atomically (circle) | 1000 | 8958 ns | 9542 ns | 12.0 µs | 22.0 µs |
| dense: 4096 random writes | 500 | 10.8 µs | 11.6 µs | 14.2 µs | 22.1 µs |
| chunked: 4096 random writes | 500 | 3792 ns | 3959 ns | 4917 ns | 17.5 µs |
| dense: 4096 neighbourhood reads | 500 | 13.5 µs | 14.0 µs | 17.4 µs | 31.2 µs |
| chunked: 4096 neighbourhood reads | 500 | 16.0 µs | 17.1 µs | 20.8 µs | 27.7 µs |
| dense: full scan 500x300 | 300 | 20.4 µs | 21.8 µs | 25.2 µs | 27.1 µs |
| chunked: full scan 500x300 | 300 | 22.6 µs | 23.5 µs | 26.9 µs | 35.1 µs |
| item lookup by ID | 1000 | 3 ns | 4 ns | 4 ns | 5 ns |
| item lookup by tile | 1000 | 5 ns | 5 ns | 7 ns | 16 ns |
| item search | 1000 | 3000 ns | 3200 ns | 4350 ns | 13.2 µs |
| inventory: stage transfer of 10 between 40-slot bags | 2000 | 433 ns | 450 ns | 575 ns | 3158 ns |
| inventory: add to a 40-slot bag | 2000 | 254 ns | 270 ns | 1683 ns | 9087 ns |
| transaction: pay and move items, commit | 5000 | 1875 ns | 4292 ns | 12.8 µs | 155.6 µs |
| dialog: build | 2000 | 1554 ns | 2158 ns | 6620 ns | 80.1 µs |
| dialog: render text | 2000 | 3441 ns | 3787 ns | 6366 ns | 19.4 µs |
| dialog: render native | 2000 | 1800 ns | 1841 ns | 2250 ns | 64.7 µs |
| dialog: open and answer | 2000 | 958 ns | 1000 ns | 1125 ns | 2208 ns |
| entities: nearby 8 tiles, 5000 entities | 2000 | 1083 ns | 1458 ns | 1625 ns | 2417 ns |
| path of 56 columns | 500 | 19.5 µs | 50.9 µs | 70.2 µs | 182.0 µs |
| simulation tick, 20 players, 1 world | 2000 | 5000 ns | 11.0 µs | 14.0 µs | 42.0 µs |
| simulation tick, 100 players, 1 world | 2000 | 34.0 µs | 57.0 µs | 69.0 µs | 292.0 µs |

| World | tiles | snapshot | in-memory tiles |
|---|--:|--:|--:|
| 50x30 varied | 1500 | 2.7 KiB | 11.7 KiB |
| 100x60 varied | 6000 | 8.0 KiB | 46.9 KiB |
| 200x120 varied | 24000 | 27.5 KiB | 187.5 KiB |
| 500x300 varied | 150000 | 144.2 KiB | 1171.9 KiB |

| Memory | value |
|---|--:|
| tile | 8 bytes |
| world 100x60, resident, average of 2000 | 48.5 KiB |
| connected player without containers, average of 20000 | 1411 bytes |

## Reading the results

- One tick at 20 Hz has 50 ms. The simulated tick for 100 players took 69 µs at
  p99. It includes physics, digging, crafting, payments and events, but not
  encoding or sending anything.
- Generation time depends on the preset. The slowest is floating islands, which
  evaluates noise per tile instead of per column. Generate large worlds outside the
  tick, because 23 ms is almost half of it.
- `Economy` commits are in memory. A durable commit adds one write to the log,
  whose cost depends on the disk and was not measured.

## Dense or chunked tiles

Dense storage read neighbours 16% faster and scanned 10% faster at p50. Chunked
storage wrote 2.9 times faster, but part of that is unequal work: the dense grid
also checks bounds, compares with the old value and marks chunks as dirty. At
under 3 ns per write either is far from being a bottleneck. Dense storage stays
because it is simpler, uses one allocation and serves the common reads better.
Chunks would pay off for worlds that are mostly empty or loaded in parts.
