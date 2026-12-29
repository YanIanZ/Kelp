# Security review of the foundation

Self-review by the author of the code. An independent review is still required
before any of this handles real players. The scope is the new toolkit. The listener,
login and helper process are covered by [SECURITY.md](../../SECURITY.md).

## Properties and their evidence

| Threat | Control | Test |
|---|---|---|
| Replayed, duplicated or stolen dialog answers | One token per showing and session, consumed on acceptance | `answers_are_bound_validated_and_single_use` |
| Forged price, field or action | Server context is never sent, unknown fields and disabled actions are refused | same |
| Markup injected through names or messages | Text is stored as spans and escaped by each renderer | `content_cannot_escape_any_renderer`, `native_round_trip_cannot_be_injected` |
| Passwords in logs | `Debug` prints field names only | `answers_are_bound_validated_and_single_use` |
| Duplicated money or items | Atomic commit, unique keys, revision checks, no negative or overflowing amounts | `tests/value.rs` |
| Loss or duplication in a crash | Journal before publication | `economy_survives_a_crash_at_every_log_position` |
| Two servers writing one store | Create-only journal keys and version checks | `stale_writers_are_rejected` |
| Rights revoked between menu and action | Rights are checked at commit | `transactions_check_rights_when_committed` |
| Staff promoting themselves or locking out seniors | Only held rights can be allowed or denied, managers need `permission.admin` to change each other | `actors_cannot_escalate` |
| Digging through walls or from afar | Range and visible face from the server's position | `paths_sight_and_reach`, `guard_records_and_enforces` |
| Memory or time exhaustion | Limits on queues, containers, edits, paths, commands, documents and nesting | limit cases in each suite |
| Damaged or oversized snapshots | Size limits, checksum, exact tile count | `snapshots_deltas_and_manager` |
| Discovering hidden commands | Same answer as for unknown commands | `permissions_cooldowns_middleware_and_audit` |

20 deliberate faults were inserted one at a time. Tests caught 18 at first. One
fault let fast bodies pass through thin walls, which led to a new test that catches
it. The last removed a check that a second one repeats, so behavior did not change.

## Found and fixed during review

- Someone with `permission.manage` could deny everything to an administrator.
- A caller could use the key `refund:N` first and block that refund forever.
- Containers could be changed outside the journal, which could lose items.

## Open risks

| Risk | Severity | Handling |
|---|---|---|
| Checksums detect accidents, not attackers | Medium | Whoever can write to the store can change balances. Protect the store itself |
| Lookalike letters in names and titles | Medium | Player names are limited to ASCII. Other text is not |
| Random numbers are predictable to anyone who knows a seed | Medium | Use a secret seed for loot with real value |
| World and economy commit separately | Medium | Fixed order: a crash can lose, not duplicate |
| `Authority::Server`, `None` as actor and `get_mut` skip checks by design | Medium | Review every use when connecting client input |
| Movement still depends on Comfort's integrity settings | Low | `entities::physics` simulates, it does not judge clients |
| No fuzzing of parsers | Low | Candidates: `parse_response`, `tokenize`, `World::from_snapshot` |
