# Handoff

State on 2026-12-30, branch `engineering/comfort-1.7` in the worktree `Kelp-next`. It
continues `v0.9`. The [earlier handoff](../engineering/SESSION_HANDOFF.md) still describes
the server, Nemo and how to play. Its limits on Comfort 1.6 and redb no longer apply.

**Done:** R1 to R3 in 40a00ce. [Items on the ground](GROUND.md) with drop, pickup and trash.
What blocks and trees leave lies on the ground now.

Gems from trees replaced the test credits 1:1. The currency is still called `credit` in the
database.

**Waits for the owner:** whether broken blocks are lost and leave gems, see
[the ground](GROUND.md#gems). The prices have to change with it.

Auctions and offers take all goods that can change hands, by number or by name.

[Signs](SIGNS.md) work.

**Next:** doors with destinations and path markers (W10). Item 12 and 17 others have action 2,
1684, 1912, 4446 and 4482 are the markers. The client gets 1, the length in two bytes, the label
and a byte that is 8 for a locked door. Entering one is packet 7, see `listener/door.rs`.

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
