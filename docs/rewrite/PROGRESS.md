# Progress of the rewrite

Started on 2026-12-30 on the branch `engineering/comfort-1.7`. The owner decided that Kelp
moves to Comfort 1.7 and that every eligible feature of Wureta is written anew.

## Milestones

| | Content | State |
|---|---|---|
| R0 | Inventory | Done before, see below |
| R1 | Comfort 1.8 | Builds and passes all tests. [Matrix](COMFORT_COMPATIBILITY.md). The revision is not published |
| R2 | redb | Done. Ledger, accounts, checkpoints, styles and kept logins, with migration. PostgreSQL removed |
| R3 | Formats | [`.kwrld`](KWRLD.md) done. The others wait until something needs them |
| R4 | Players and accounts | Logins, levels, clothes, [status, titles and notebook](PERSONA.md). No other settings |
| R5 | Worlds and gameplay | Worlds, movement, blocks, signs, [boards and mailboxes](BOARDS.md), doors and portals, [hazards, checkpoints, switches, gates](ACTING_BLOCKS.md), [dice](DICE.md), [blocks that hold goods](CASES.md), [storage boxes](STORAGE.md), [weather](WEATHER.md) |
| R6 | Items | Bag, store, [the ground](GROUND.md), trash, [cooking and meals](KITCHEN.md), [sewing](SEWING.md), [chemistry](CHEMISTRY.md), [forge](FORGE.md), [silkworms](SILKWORMS.md), [abilities of clothes](ABILITIES.md), [colors of a player](COLORS.md), [effects on players](EFFECTS.md), [paint, glue and sprays](DECORATION.md), [fishing](FISHING.md), [battle pets](PETS.md) |
| R7 | Farming | Seeds, trees, mixing, harvests, gems in trees and blocks, [providers](PROVIDERS.md) |
| R8 | Ownership | Whole worlds, and [areas](LOCKS.md) under four locks |
| R9 | Economy | Gems, 1:1 from test credits |
| R10 | Trade, store, vending | Trades and offers for all goods, behind a switch. [Vending machines](VENDING.md) |
| R11 | Auctions | For all goods, behind a switch, with recovery |
| R12 | Commands and blocks | 24 of 279 commands, 19 of 78 kinds of blocks, 18 more in part |
| R13 | Social | Friends, ignoring and [mail](MAIL.md) behind a switch. No guilds |
| R14 to R16 | Quests, events, moderation | [Missions](MISSIONS.md), bans, sanctions and reports. No events |
| R17 | Dialogs | 37 of 566 |
| R18 to R20 | Security, performance, recovery | Not started for this phase |

## Where the inventory is

The documents of the migration are kept instead of being written twice:

| Wanted | Place |
|---|---|
| Features, decisions, dependencies | [Matrix](../migration/WURETA_FEATURE_MATRIX.md), [dependencies](../migration/DEPENDENCY_GRAPH.md) |
| Counts of coverage | [Current progress](../migration/CURRENT_PROGRESS.md), made by `tools/wureta_migration.py` |
| Commands, dialogs, blocks, one entry each | Local files in `docs/migration`, not in Git, because they describe a private repository |
| Intended changes, deferred features | [Changes](../migration/BEHAVIORAL_CHANGES.md), [deferred](../migration/DEFERRED_FEATURES.md) |

The matrix still marks 15 systems as DEFER. The assignment of 2026-12-30 makes them
eligible again, except payments and custom items. Their targets have to be set anew.

## Verified in this phase

| What | Result on 2026-12-30, macOS |
|---|---|
| Rust tests, documentation examples, Clippy | See the last commit |
| `listener_qa.py`, `world_qa.py`, `crash_qa.py` on redb | Passed |
| Moving ledger and accounts of real builds of 11b3ed0 and 1bfdfa4 | Passed, both refuse afterwards |
| Power failure in the middle of a commit | No state was lost or half stored |
| Linux, CI | Not run. CI cannot fetch the unpublished Comfort |
| Items on the ground after the server was killed | All there, `world_qa.py` |
| Stock client | Not tested |
| 100 to 5,000 players | Not tested |
