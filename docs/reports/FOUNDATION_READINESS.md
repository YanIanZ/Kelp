# Foundation readiness

Assessed on 2026-12-29 for the first round. The state of this branch is in the
[integration status](INTEGRATION_STATUS.md).

## Verdict: FOUNDATION_PARTIAL

Developers can build and test gameplay offline with the toolkit today. It is not
FOUNDATION_READY, for three reasons:

1. The live listener uses the toolkit for the dialog studio, terrain, Kelp Supply and
   world storage, but only when switched on. By default nothing built with it reaches a
   player yet.
2. Native dialogs were checked with the QA client, not on a stock client. Toggles and
   choices have no verified native command.
3. The code was reviewed only by its author.

## Criteria

All evidence runs with `cargo test` unless another command is named.

| # | Developers can | Result | Evidence |
|---|---|---|---|
| 1 | Create dialogs without transport payloads | Yes | `tests/dialogs.rs` |
| 2 | Register validated items | Yes | `items::catalog` tests, `dev item-validate` |
| 3 | Generate deterministic worlds | Yes | Frozen hashes, equal in debug and release builds. One platform tested |
| 4 | Edit regions safely | Yes | `editing_shapes_stamps_undo_and_masks` |
| 5 | Create typed commands | Yes | `tests/commands.rs` |
| 6 | Check permissions consistently | Yes | `permissions` tests, `transactions_check_rights_when_committed` |
| 7 | Move items and money atomically | Yes | `tests/value.rs` |
| 8 | Create recipes and reward tables | Yes | `tests/gameplay.rs` |
| 9 | Schedule domain events | Yes | `schedule_orders_repeats_and_cancels` |
| 10 | Define NPCs and quests | Yes | `tests/gameplay.rs` |
| 11 | Simulate gameplay offline | Yes | `dev simulation`, identical on repetition |
| 12 | Save and restore worlds and players | Yes | `tests/persistence.rs` with Comfort's log. PostgreSQL through `tools/postgres_qa.sh` |
| 13 | Inspect worlds visually | Yes | `dev world-preview` |
| 14 | Preview dialogs without a client | Yes | `dev dialog-preview` |
| 15 | Extend gameplay without engine changes | Yes | Handbook adds a generation stage, dialogs, commands and content from outside the crate |

## Validation on this date

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --locked --all-targets -- -D warnings`, also with `postgres` | Passed |
| `cargo test --locked` | 127 passed, 1 ignored because it needs ENet sources |
| `cargo test --locked --doc` | 21 passed |
| The ignored test through `tools/loopback.sh` | Passed |
| `tools/listener_qa.py`, `tools/postgres_qa.sh` | Passed with default settings and with all toolkit paths on |
| `tools/check_helper.sh` | Passed |
| Nemo's paired tests from `tools/qa.sh` | Protocol 230 with observers passed with all toolkit paths on. Protocol 228 not run |

## What would make it ready

The next steps in the [progress file](../engineering/FOUNDATION_PROGRESS.md), one
session with a stock client, and an independent review of `economy`, `storage` and
`dialogs::session`.
