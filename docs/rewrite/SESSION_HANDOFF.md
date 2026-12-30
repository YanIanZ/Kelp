# Handoff

State on 2026-12-30, branch `engineering/comfort-1.7` in the worktree `Kelp-next`. It
continues `v0.9`. The [earlier handoff](../engineering/SESSION_HANDOFF.md) still describes
the server, Nemo and how to play. Its limits on Comfort 1.6 and redb no longer apply.

**Done:** R1 to R3 in 40a00ce. [Items on the ground](GROUND.md) with drop, pickup and trash.
What blocks and trees leave lies on the ground now.

**Next:** gems (R7, R9).

1. Rules of Wureta (`/Volumes/Ext/DevCache/kelp-next/wureta-src/src/server/blocks`):
   `tile_yield.rs` has `gems_` with the bonuses, `tile_yield_items.rs` has `gem_split`,
   `gem_pile` and `max_gems3`, `tile_yield_drop.rs` has the joining of gem piles in
   `world_drop` and picking them up in `pickup_in`. Write the behavior down first.
2. Gems replace test credits 1:1. On the ground they are items, 112. Taking them destroys the
   items and deposits money in one entry. Neither total may drift, and a full wallet leaves
   the rest where it is.
3. With gems, decide with the owner whether broken blocks are usually lost, as in Wureta.
4. Then auctions and offers for all items, not only dirt and rock, then signs and doors.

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
