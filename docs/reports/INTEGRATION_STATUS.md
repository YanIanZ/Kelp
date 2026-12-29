# Integration status

2026-12-29, branch `feature/toolkit-next`, not merged. Verdict stays
FOUNDATION_PARTIAL. No part is ready for production: no stock client has confirmed any
of it, nobody but the author has reviewed it, and it was never run under real load.

## The ten priorities

"Listener" means reachable by a connected player when the flag is on. All flags are
off by default. "Manual QA" is UNVERIFIED for every row, so it has no column.

| # | Feature | Implemented | Listener | Persistence | Automated tests | Blockers |
|---|---|---|---|---|---|---|
| 1 | Toolkit utilities: chat, private messages, friends, ignore | Yes | Yes, `SOCIAL` | Friends and ignore lists | Rust, UDP with 3 players | Look of the lines |
| 1 | Groups, mail | Yes | No | No | Rust | No screens designed |
| 2 | World generation: strata, dungeons, islands | Yes | Yes, `TERRAIN=features`, new worlds only | Yes | 150 feature worlds, UDP | Look, ledge heights |
| 2 | Cave decoration, ores, plants, liquids | Yes | No | Yes | Rust | Verified item IDs |
| 3 | Dialog builder: studio | Yes | Yes, `DIALOGS` | Styles | Rust, UDP | Look |
| 3 | Choices, toggles, rules between inputs | Yes | No | None | Rust | Native commands unknown |
| 4 | Store, auctions, offers, trades | Yes | Yes, `STORAGE`, `MARKET` | Yes | Rust with faults, UDP, PostgreSQL | Decision on test credits |
| 5 | World editing: bulk fill for operators | Yes | Yes, `PERMISSIONS` | Yes | Rust, UDP | Look |
| 5 | Other tools: scatter, smooth, stamps, undo | Yes | No | None | Rust | They create or destroy blocks. Need a rule for who pays |
| 6 | Persistence and recovery | Yes | Yes, `STORAGE` | Yes | Failure at every write, SIGKILL, PostgreSQL | Load not measured |
| 7 | World rights and ownership | Yes | Yes, `PERMISSIONS` | Yes, with audit | Rust, UDP | Look |
| 7 | Items on the ground, health, entities | Yes | No | No | Rust | Packets unknown |
| 8 | Commands, operator role, sanctions, reports | Yes | Yes | Sanctions, reports | Rust, UDP | Bans are not enforced at login |
| 9 | Developer tools, `nemo-verify` | Yes | Not applicable | None | `tests/devtools.rs` | None |
| 10 | Nemo releases | Yes | Yes, checked at start | Local copy | Real HTTPS service | New items need client IDs |

## Flags

All take the value `toolkit` unless noted.

| Variable | Needs | Effect |
|---|---|---|
| `KELP_QA_DIALOGS` | | Dialog studio |
| `KELP_QA_TERRAIN` | | Shared generator. `features` adds strata, dungeons and islands |
| `KELP_QA_STORAGE` | `TERRAIN` | One journal for value and worlds |
| `KELP_QA_PERMISSIONS` | `STORAGE` | Owners decide who builds |
| `KELP_QA_SOCIAL` | | Chat, friends, reports |
| `KELP_QA_MARKET` | `STORAGE` | Auctions, offers, trades. Test credits become transferable |
| `KELP_QA_OPERATORS` | | Comma-separated existing accounts with staff commands |
| `KELP_QA_NEMO_COPY`, `_KEY`, `_RELEASE` | Each other | Verify a Nemo release at start |

## Found and fixed while integrating

- An auction that had ended but still had a record could lose its receipt to
  archiving. The next start would have failed.
- In worlds with sky islands players could arrive on an island above the door.
- In an open world a listed visitor could take themselves off the list and build. An
  administrator denied `break` could lift the same denial for someone else that way.
- Limits for commands and chat were tied to an ID that changes on entering a world.

## Security

Open points:

- Direct payments between players and through auctions are possible while `MARKET` is on,
  although test credits were meant to stay with their owner.
- A ban does not stop a login.
- Refused edits are only counted. An owner cannot see who tries.
- Every commit waits for the disk inside the simulation loop. Many quick commits from
  several players slow everyone down. Command and edit limits bound it per account.
- Chat has an empty word filter.
- The operator list is as trustworthy as the server's environment.

## Migration

- No SQL migration. PostgreSQL keeps version 6 and Comfort's own tables.
- New documents: `kelp-auction`, `kelp-offers`, `kelp-relations`, `kelp-moderation`,
  `kelp-receipts`. Worlds gain optional fields.
- One way: once a world has roles or a log, older Kelp builds refuse the ledger without
  changing it. Checked with `KELP_QA_OLDER`. Copy the store before switching flags on.
- Switching flags off again works with this build. Running auctions then wait.

## Performance

Old and new release builds, alternating, five runs each, one machine. Medians of 29
measurements are within 4 percent, two are 5 to 7 percent faster. The offline
simulation tick went from 33 to 35 µs with 100 players and from 4 to 5 µs with 20,
where the clock counts whole microseconds. A longer simulation used about 3 percent
more CPU. The cause was not looked for. Latency of the listener was not measured.
