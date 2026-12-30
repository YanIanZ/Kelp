# Handoff

State on 2026-12-30, branch `engineering/comfort-1.7` in the worktree `Kelp-next`. It
continues `v0.9`. The [earlier handoff](../engineering/SESSION_HANDOFF.md) still describes
the server, Nemo and how to play. Its limits on Comfort 1.6 and redb no longer apply.

**Next:** R6, items on the ground.

1. Rules of Wureta (`/Volumes/Ext/DevCache/kelp-next/wureta-src/src/server`):
   `blocks/tile_yield_drop.rs` has `world_drop` (merging, limit of a world), `pickup_in`
   (reach of 8 tiles) and `action_drop` with its dialog. `blocks/tile_yield.rs` has
   `break_rewards`, `harvest_seed` and gems. `leftovers/leftovers_pickup.rs` has the way
   around walls. Write the behavior down first, then the code anew.
2. `src/entities/ground.rs` already keeps the items of a world on the ground in a container
   of kind `World`, so totals add up. It is not connected. Its positions are in memory only.
   They have to be in the same journal entry as the items, and in the snapshot of the world.
   Without that, a crash leaves items in a container that nobody can reach.
3. The network helper has to let packets of kind 14 and 17 pass.
4. Then gems from blocks, exchanged 1:1 with test credits.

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

- redb closes with a full sync, which takes seconds on a busy disk. Wait for
  `Ledger::shut` before opening the same file again.
- Comfort hides the reason of storage errors. A lock looks like damage.
- `tools/run_tests.sh` builds once and runs the test binaries side by side.

**Limits:** local commits without trailers. No push, merge, tag or release without approval.
Never push or change Comfort.
