# Handoff

State on 2026-12-31, branch `engineering/comfort-1.7` in the worktree `Kelp-next`. It
continues `v0.9`. The [earlier handoff](../engineering/SESSION_HANDOFF.md) still describes
the server, Nemo and how to play. Its limits on Comfort 1.6 and redb no longer apply.

**Done:** R1 to R3 in 40a00ce. [Items on the ground](GROUND.md) with drop, pickup and trash.
What blocks and trees leave lies on the ground now.

Gems from trees replaced the test credits 1:1. The currency is still called `credit` in the
database.

Broken blocks are lost and leave a seed or gems, as the owner decided. The store charges more
than they are worth, see [the ground](GROUND.md#what-a-broken-block-leaves).

Auctions and offers take all goods that can change hands, by number or by name.

[Signs](SIGNS.md), [boards and mailboxes](BOARDS.md) and [doors](DOORS.md) work.

Accounts, checkpoints, dialog styles and kept logins are in redb. Nothing is stored in files
any more. `Records` in the ledger gives access without keeping the database open.

[Status, titles and the notebook](PERSONA.md) work. The billboard waits for vending.

[Hazards, checkpoints, switches and gates](ACTING_BLOCKS.md) work, with 96 more blocks.

[Dice and rock, paper, scissors](DICE.md) work, with contests and no stakes.

[Display blocks, shelves, mannequins and donation boxes](CASES.md) hold goods in containers of the ledger.

[Vending machines](VENDING.md) sell for gems, and `/shops` finds DigiVends.

[Storage boxes](STORAGE.md) keep goods, with upgrades and a log of moves.

[Providers](PROVIDERS.md) give goods over time. Those are the first items that players only hold,
`blocks::goods`. [Ovens and meals](KITCHEN.md) use them, with fruit that grows on trees.

[Weather machines](WEATHER.md) change the sky of a world, one at a time.

Some have settings. Their pages use the item picker of the client, `Input::item`.

[Locks](LOCKS.md) protect a part of a world. Rebuild the transport after pulling them, because the
helper has to know packet kind 15: `bash tools/build_transport.sh target/enet target/transport`.

[Sewing](SEWING.md) makes clothes that the store does not sell. Items without a price are only made.

[Chemistry](CHEMISTRY.md): a laboratory that mixes what lies in it, and Chemsynth, whose tanks clients draw.

[The forge](FORGE.md) uses what some blocks hide.

[Silkworms](SILKWORMS.md) make silk, with days that `KELP_QA_WORM_DAY` shortens for tests.

[Abilities of clothes](ABILITIES.md) reach clients in packet kind 20, and the server checks reach and damage.

[Colors of a player](COLORS.md) are stored beside the clothes.

[Effects on players](EFFECTS.md) use packet kind 19, so rebuild the transport after pulling them.

[Paint, glue, fire and sprays](DECORATION.md) keep the look of a tile in spare bits of its flags.

[Fishing](FISHING.md) uses packet kind 31, so rebuild the transport after pulling it.

[Battle pets](PETS.md) use packet kind 33, so rebuild the transport after pulling them.

[Missions](MISSIONS.md) count what is stored and pay once.

[Mail](MAIL.md) keeps goods in the ledger and letters in a record for each account.

**Next:** the owner gave the assignment R01 to R15 on 2026-12-31. Its order, state and next step are in
[IMPLEMENTATION_STATE.md](../qa/IMPLEMENTATION_STATE.md). Kelp uses Comfort 1.8 now.

**Assignment of the owner, 2026-12-30, in short:** Comfort 1.7 as the base, redb as the only
store, `.kwrld` and further formats only through Comfort. Write every eligible feature of
Wureta anew: specify, list defects of the old one, design, build, test, then the next one
without asking about routine matters. Keep verified work of Kelp. No player data of Wureta,
no custom items, no new currencies. Nemo keeps HTTPS and its own store, Retro research. 5,000
active players are the goal, 20,000 are research, measured at 100, 250, 500, 1,000 and so on.
Report in Indonesian with counts, and never call something verified that was not seen.

**Before the owner plays with a build of this branch:** stop the servers and run
`dev ledger-migrate --root DIR`, then with `--apply`, for the account directory of the play
servers. `update.sh` does not do this. Until then the new build refuses to start and
changes nothing.

**Learned:**

- `Repository::put` is for one writer per key. Two that create the same key can overwrite each
  other's parts. Records that anyone may create need a single value, as in `storage/accounts.rs`.
- `KELP_QA_UPGRADE_FROM` needs a build of 11b3ed0, 1bfdfa4 or fab1285. They are in
  `/Volumes/Ext/DevCache/kelp-next/upgrade`.
- Items are only made or destroyed together with a tile, or in a transaction of the economy.
- A tile whose detail names a container cannot be changed until it is empty. Whoever moves the
  goods calls `WorldTransaction::empties`.
- What a client does with unknown bytes can be read from `libgrowtopia.so` of the Android package.
  Search the disassembly for the numbers of items.
- A punch that acts still damages the block. A test with few punches per block breaks it.
- `Kind`s of Wureta have other names than the bytes: dice are `Random_Block`. Search for both.
- `WorldAction::ManageSettings` starts at co-owner. Administrators do not have it.
- A client only hears of a changed bag with `Change::Tile`, `Ground`, `Purchase` or `Bag`.
- Clients read more bytes for some actions, whatever the flags say, and crash without them. A test
  in `blocks.rs` has the list. `world/official_map.rs` of Wureta has the layouts.
- redb closes with a full sync, which takes seconds on a busy disk. Wait for
  `Ledger::shut` before opening the same file again.
- Comfort hides the reason of storage errors. A lock looks like damage.
- `tools/run_tests.sh` builds once and runs the test binaries side by side.

- Within a batch the revision of the economy stays the same. Make keys of transactions from
  `Economy::receipts`.

**Limits:** local commits without trailers. No push, merge, tag or release without approval.
Never push or change Comfort.

## Owner's wish of 2026-12-31

"All growtopia style harus masuk kedalem": everything in the style of Growtopia has to be in.
Taken as features and look alike: blocks, machines and systems, with dialogs, texts and effects
as players know them. Machines with settings count too, so nothing is left out because it is odd.
