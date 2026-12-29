# Foundation progress

Checkpoint of 2026-12-29 on branch `dev/nemo-world-qa` after 2c91a72. The work is
on `feature/toolkit-next` and not merged. States per capability are in the
[utility matrix](UTILITY_MATRIX.md).

## What was found

- Baseline: 37 Rust tests, all passing except one that needs local ENet sources.
  The crate held a native QA listener with account login, a dialog studio, a store,
  four persisted items and one terrain generator.
- `Kelp-foundation`, `Kelp-internal-qa` and `Kelp-retro` are worktrees with
  uncommitted work by others. They were read and not changed.
- Comfort provides IDs, storage, a ledger, integrity checks and a tick loop. Its
  gameplay helpers are too small to build on, see [architecture](ARCHITECTURE.md).

## What was added

Modules `base`, `text`, `dialogs`, `messages`, `items`, `inventory`, `worlds`,
`entities`, `players`, `effects`, `commands`, `permissions`, `economy`, `gameplay`,
`social`, `events`, `storage`, `security`, `integrations`, `testing` and `devtools`.
Existing source changed in `src/lib.rs` (module declarations), `src/main.rs` (the
`dev` command) and the listener, which has two opt-in paths described below.

## Checklist

- [x] M01 to M20: usable APIs with tests
- [x] M22 to M25: tools, measurements, handbook, audit
- [x] P0 economy: Kelp Supply on the toolkit economy, behind `KELP_QA_STORAGE`
- [x] P1 worlds: saving, journal, crash recovery, behind `KELP_QA_STORAGE`
- [x] P4 Comfort: candidate 774f9c1 needs no changes, see below
- [ ] P2 and P3: items marked NOT_STARTED in the [matrix](UTILITY_MATRIX.md)
- [ ] M21: replace the mock with a Nemo client once endpoints exist
- [ ] Stock client: PENDING_MANUAL_QA, see the
      [checklist](../qa/MANUAL_CLIENT_CHECKLIST.md)

All listener paths are off by default and the old ones remain as a fallback.

| Switch | Code | Replaces |
|---|---|---|
| `KELP_QA_DIALOGS=toolkit` | `src/listener/studio.rs` | `dialogs::Editor::handle` |
| `KELP_QA_TERRAIN=toolkit` | `src/listener/generated.rs` | `terrain::generate` |
| `KELP_QA_STORAGE=toolkit`, needs terrain | `src/listener/ledger.rs` | `Store::bag`, `Store::save_bag` |

## Decisions

- Money, items and tiles share one journal, because digging changes a bag and a
  world together. See [persistence](PERSISTENCE_STATUS.md).
- The new store starts empty beside the old one. The approved reset of QA data was
  not needed and nothing was deleted.
- Comfort's PostgreSQL adapter is used instead of new Kelp tables.
- Comfort was pinned to 418e75e in the first round. This branch uses 566315e. A scratch copy built against 774f9c1 passed Clippy
  with all features and the test suite. Network and PostgreSQL QA were not run on it.

## Second round, branch `feature/toolkit-next`

Built in the separate worktree `Kelp-next`, on a copy of the uncommitted work
described above. It is on the same branch. The listener was not changed, so nothing
here reaches a player. New modules: `worlds::generation::features`,
`worlds::survey`, `worlds::editing::tools`, `dialogs::rules`, `dialogs::templates`,
`gameplay::market`, `entities::ground`, `entities::vitals`, `social::chat` and
`permissions::builder`. States are in the [matrix](UTILITY_MATRIX.md),
compatibility in the [audit](../reports/COMPATIBILITY_AUDIT.md).

Running auctions are stored through `Repository::create_auction`, `commit_auction`,
`load_auctions` and `delete_auction`. The step is written before its payment, and
its receipt decides after a crash whether it happened.

To bring it back, copy the changed files onto `dev/nemo-world-qa` after the client
check. Behavior of existing code changed in one place: rules added inside a nested
dialog layout now apply to the whole dialog, which only matters to new code because
rules are new. The preview encoder was split without changing its output.

## Third round: integration

Rights, chat, market, operators and Nemo releases are connected, see the
[integration status](../reports/INTEGRATION_STATUS.md). The statement above that the
listener was not changed describes the second round only.

## Next steps, in order

The [roadmap](../../ROADMAP.md) schedules client checks and the independent review for
0.9.1. Until then:

1. Publish the Comfort revision so that CI can run, see the
   [review](../reports/REVIEW_0_1.md#ci). Only its maintainer can do this.
2. 0.3.0: sessions of connected players are extended, see [sessions](../AUTH.md).
3. 0.4.0: closed reports are kept for 90 days, ended sanctions for 365.
   0.5.0: PostgreSQL under load is [measured](../reports/REVIEW_0_1.md#postgresql).
4. 0.8.0: purchases, rights and entering a stored world no longer wait for the disk. The
   rest is listed in the [review](../reports/REVIEW_0_1.md#confirmed-and-open).
5. Merge `Nemo-resume` into `Nemo-delivery`, see the
   [plan](../reports/NEMO_DIVERGENCE.md).

## How to verify

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --release -- dev benchmark
```
