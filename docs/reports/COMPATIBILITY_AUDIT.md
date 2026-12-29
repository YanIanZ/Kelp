# Compatibility audit

Done on 2026-12-29 with the working tree of `feature/toolkit-next`. Nothing was
changed in Comfort or Nemo.

## Comfort 1.6 development

Since 2026-12-30 the pin is `e1d92ab`. Its runtime crates and PostgreSQL adapter have the
same content as `566315e`, except for two examples, so what follows still applies. Later that day it moved to
`1c00bbb`, which only changes how verified backups read the log. Kelp does not use them.
The store format is the same, and an older build of Kelp still opens it.

This branch pins `566315e`, the newest commit of the local branch
`engineering/post-1.5-development` in `comfort-next`, 41 commits after the
previous pin `418e75e`. The commits call themselves 1.6, but no 1.6.0 is tagged and
the crates still report version `1.2.0-rc.1`. `dev/nemo-world-qa` and the running QA
build stay on `418e75e`.

No source change was needed. All of these passed with the new pin: every Rust test,
documentation tests, Clippy with all features, `tools/listener_qa.py` and
`tools/postgres_qa.sh` with default and with all toolkit paths, `tools/loopback.sh`,
`tools/check_helper.sh` and Nemo's paired tests on protocols 228 and 230.

### The storage format changes in one direction

Comfort 1.6 remembers the highest version of deleted records. With
`KELP_QA_STORAGE=toolkit` this has consequences:

| Store | Upgrade from `418e75e` | Going back |
|---|---|---|
| `ledger.wal` | Passed: purchases, bags, tiles and ownership written by the old build and killed with SIGKILL were continued by the new one | Refused by the old build. The file is not changed |
| PostgreSQL | Passed, adds the table `comfort_kv_floor` | **Not refused.** An old build would write past the new table. Never do this |
| Bag files, default mode | Passed | Not affected, Comfort does not store them |

Before a real store is opened with this build:

1. Stop the old Kelp and make sure no other process writes to the store.
2. Keep a copy of the whole account directory, or a `pg_dump`.
3. Start the new build once and check it with `dev ledger-inspect`.
4. To go back, restore the copy. Everything done since is lost.

Repeat the upgrade test with an older binary at any time:

```sh
KELP_QA_UPGRADE_FROM=/path/to/older/kelp-server KELP_QA_DIALOGS=toolkit \
KELP_QA_TERRAIN=toolkit KELP_QA_STORAGE=toolkit python3 -B tools/listener_qa.py
```

## Nemo

| Nemo | Its Comfort | Check | Result |
|---|---|---|---|
| `Nemo` 434f8aa | `418e75e` | `tests/kelp_qa.py --observers`, protocols 228 and 230, and 230 with a dropped connection | Passed |
| Same | | `tools/qa_client.py` with all toolkit paths | Passed |
| `Nemo-resume` 9a6f850 with local changes | `1792ba9` | `tools/qa_client.py` with all toolkit paths | Passed |

Nemo and Kelp talk through a local socket and share no Comfort types, so different
revisions work together. Nemo itself was not tested on 1.6. Its own tests clear all
`KELP_` settings, so they ran without toolkit paths.

Open points:

- `Nemo` and `Nemo-resume` have diverged and need to be reconciled.
- Remembered login on the native client needs Kelp changes that neither this branch
  nor `dev/nemo-world-qa` contains. They are in the live QA copy and, for
  `admission.rs` identically, committed on `feature/kelpid-authority`.
- Correction: `Nemo-delivery` does serve signed item and asset releases. See the
  [contract](../engineering/NEMO_CONTRACT.md) and the [worktrees](NEMO_DIVERGENCE.md).
