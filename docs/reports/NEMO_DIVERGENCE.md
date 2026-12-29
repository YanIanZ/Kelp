# Nemo worktrees

Since 2026-12-30 this branch has Kelp's side of the remembered login, and
`Nemo-delivery` has the matching request. What is still needed is in the
[requests](NEMO_REQUESTS.md).

Read on 2026-12-29. No Nemo file, branch or commit was changed.

| Worktree | State | Contains |
|---|---|---|
| `Nemo` 434f8aa | Clean | Base of the newer work. Ten commits after `Nemo-resume` |
| `Nemo-delivery` c976c2e | Clean | `Nemo` plus five commits: signed registry, ranges, delta, logout, load tests |
| `Nemo-security` c976c2e | Uncommitted | `Nemo-delivery` plus identity, risk and intelligence modules |
| `Nemo-internal-qa` 933e39c | Uncommitted | Native logout. Source and tests are identical to commit 60907a5 in `Nemo-delivery` |
| `Nemo-resume` 9a6f850 | Uncommitted | Remembered login. The live QA service runs from here |

## Which is current

`Nemo-delivery` holds the latest committed work and is what the contract is tested
against. `Nemo-security` builds on it and is unfinished work of someone else.

## Paired tests with this Kelp

`tests/kelp_qa.py --observers` of `Nemo` 434f8aa passes with protocols 228 and 230, and
with a dropped connection. The same test of `Nemo-delivery` fails: its login step gets
429 Too Many Requests from Nemo. It fails the same way with Kelp from before this round,
so either its limits or its test need a change there. Only the release delivery of
`Nemo-delivery` is confirmed, not its login with Kelp.

## Only in `Nemo-resume`

- `Gateway::native_resume` and control operation 6, which log a remembered player in
  without the browser form. Kelp's side is in the live copy and on
  `feature/kelpid-authority`, not on this branch.
- The dashboard handling after a native logout, and `--native-resume` and
  `--resume-menu` in its tests.

Its `device.rs` is a different version of a file that exists in `Nemo-delivery`.
Its Comfort revision is 1792ba9, the others use 418e75e.

## Merging later

1. Start from `Nemo-delivery` and settle the 429 in its paired test.
2. Port `native_resume` with its tests. Keep the `device.rs` of `Nemo-delivery`.
3. Port the matching Kelp change and test both together.
4. Only then move the live service.

Uncommitted work of all three dirty worktrees was backed up locally as patches and
archives.
