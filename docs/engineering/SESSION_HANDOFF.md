# Handoff

2026-12-30. Version 0.9.0-beta, branch `v0.9`, pushed up to 73a236f. Later commits are local.
The owner declared 0.9.0-beta. It is not tagged and not published. Read this first, then `git status` and the
[audit](../reports/FOUNDATION_AUDIT.md#before-090).

## Start here (2026-12-30, 20:30)

**Decision of the owner:** everything becomes the same as in Wureta first, numbers and rules
included. Improvements come afterwards, one at a time. Behavior is taken over, code is written
new, because the origin of GTYD is not cleared and this repository is public. Dialogs have the
content and buttons of Wureta in the one style of `DialogTheme::KELP`.

**Next, in this order:**

1. Items on the ground and picking them up. Then gems from blocks. Levels and experience are done
   (`gameplay::Progress`), without bonuses, events and the gift at level 50.
   - A broken block is usually lost and leaves a seed, gems or rarely itself. This replaces
     "the block always returns" in `farm.rs` and [the changes](../migration/BEHAVIORAL_CHANGES.md).
   - Harvests and rewards fall on the ground instead of going into the bag.
   - Gems replace test credits. Balances are exchanged 1:1, nothing may be lost.
   - Drops have to survive a crash without a new format for worlds. Not designed yet.
   - The network helper has to let packets of kind 14 and 17 pass, see below.
2. Locks, signs and doors. World Locks for trades.
3. The store of Wureta and vending machines.
4. The other buttons of the player menu. 3 of 16 work: worlds, trades, wardrobe.
5. Guilds, then events and minigames.

**Reference:** `/Volumes/Ext/DevCache/kelp-next/wureta-src`, revision a8616c1. For item 1 read
`server/blocks/tile_yield.rs`, `tile_yield_drop.rs`, `tile_yield_items.rs`.

**What the owner still has to see in the stock client:** bag, colors of the avatar, `/menu`,
clothes, the trade window, cracks and trees. The saved login and the
picture buttons of the player menu are confirmed. Ask for screenshots. Programs passed all of it.

**Learned the hard way:**

- The scripted clients read packets that a stock client ignores. Compare order, companions and
  the properties of the logon with Wureta before believing them.
- `native/enet_host.c` stops at an unknown kind of packet. `SHARED_KINDS` in `hub.rs` has the
  same list.
- `add_custom_button` with text overlaps in the client. Rows of pictures are fine.
- In `world_qa.py` wait for a new dialog, not for text that the old one had too.

**Playing:** `local-0.9/play/update.sh` in `/Volumes/Ext/DevCache/kelp-next` installs the build
of this worktree and checks that the servers are back. It ends the sessions of the players.
Nemo comes from `local-0.9/nemo-login`, branch `feature/login-answers`, and has to be built with
`--features qa-native-refresh`. Its changes are not in the repository of Nemo.

**Limits:** local commits without trailers. No push, merge, tag or release without approval.
Counts and what is done: [progress of the migration](../migration/CURRENT_PROGRESS.md).

## State

| Area | State | Evidence |
|---|---|---|
| Kelp, automated | VERIFIED on macOS | 285 tests, Clippy with and without PostgreSQL, `listener_qa.py`, `world_qa.py`, `postgres_qa.sh` |
| Kelp on Linux | VERIFIED | CI for 4a5c5f2, x86-64 and ARM64 |
| New terrain | IMPLEMENTED | The layout of Wureta, as the owner asked after three other versions |
| Stock client 5.63, macOS | PARTIAL | The owner logged in with two clients. Empty bag, gray avatars and movement out of step were found and changed, not seen again yet. Results for each row of the checklist are not recorded |
| Nemo, logout | VERIFIED | N1 to N5 with 071e2e8, four of four runs |
| Nemo, WebView login | VERIFIED with WebKit | [Fixed in 071e2e8](../reports/NEMO_REQUESTS.md#logins-from-the-webview-were-refused), in `main` since 456edfa |
| Retro telemetry | VERIFIED | `tools/retro_qa.py`, loaded by the program of Retro |
| Retro on a VPS | UNTESTED | Server and agent exist in Retro. No access to a VPS |
| Items | AUTOMATED_TESTED | 703 blocks and 491 clothes from the item file in `src/listener/blocks.rs`, punches, cracks and seeds (`cracks.rs`, `farm.rs`), names compared with the item file of client 5.63. Two clients over UDP, crash, upgrade from format 2. Not seen in a client |
| Wureta | In progress | [42 systems](../migration/WURETA_FEATURE_MATRIX.md), 7 verified by programs, 16 partial |
| Performance beyond three players | UNTESTED | |
| Independent review | BLOCKED | Needs a person who is not the author |

## Solved: sessions of idle players that ended

On 30 December 4 of 12 valid runs of `nemo_accept_qa.py --late` with 567a487 ended early.
The fault was in the test. It meant to type `/help` once every 20 seconds, but in each of
those seconds every answer started the next request. Measured: up to 118 packets in one
second. Kelp allows 120 a second and a reserve of 240, and ended the session with
`RateLimited` when the machine was quick enough. That is what the limit is for.

The test now asks once every 20 seconds. Kelp logs the kind of error and the size of a
refused packet, which is how this was found. In logs of real clients the same line appears
once after a handoff, for the connection that was left. That is harmless.

## Next

0. In Nemo `tests/remembered.py` expects the map right after `join_request`. With this version
   of Kelp the bag comes first. Change it together with the pinned Kelp revision.

1. 0.9.1: the [qualification package](../qa/QUALIFICATION_0_9_1.md) and Kelp UI.
2. The migration of Wureta, see the start of this page.
3. Kelp's exporter: tiles that change.
4. Ingestion of Retro on Linux in a container, before a VPS.

## Waiting for the owner

| What | Why |
|---|---|
| Look at `/menu`, profile, trade and store in the client | They use controls that Kelp never sent before |
| Build with the new blocks in the client | Their look, walking past plants, jumping through platforms, and the icon of the new store tab |
| Try `/warp` in the client | It gets a new map without the world menu in between. Wureta does the same, but nobody has seen it with Kelp |
| May the list of dialogs be published? | It describes the private repository of Wureta |
| Look at the new terrain, and [observations](../qa/OWNER_OBSERVATIONS.md) | Only a person can |
| [Decisions about Wureta](../migration/WURETA_FEATURE_MATRIX.md#decisions-for-the-owner) | Origin of the code, currencies, casino, payments |
| Access to a VPS | Deployment of Retro |
