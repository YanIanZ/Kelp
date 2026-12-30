# Handoff

2026-12-30. Version 0.9.0-beta, branch `v0.9`, pushed up to 73a236f. Later commits are local.
The owner declared 0.9.0-beta. It is not tagged and not published. Read this first, then `git status` and the
[audit](../reports/FOUNDATION_AUDIT.md#before-090).

**Priority since the evening of 2026-12-30:** migrate every eligible feature of Wureta before
anything new. Resume at [the progress of the migration](../migration/CURRENT_PROGRESS.md).

## State

| Area | State | Evidence |
|---|---|---|
| Kelp, automated | VERIFIED on macOS | 281 tests, Clippy with and without PostgreSQL, `listener_qa.py`, `world_qa.py`, `postgres_qa.sh` |
| Kelp on Linux | VERIFIED | CI for 4a5c5f2, x86-64 and ARM64 |
| New terrain | IMPLEMENTED | The layout of Wureta, as the owner asked after three other versions |
| Stock client 5.63, macOS | PARTIAL | The owner logged in with two clients. Empty bag, gray avatars and movement out of step were found and changed, not seen again yet. Results for each row of the checklist are not recorded |
| Nemo, logout | VERIFIED | N1 to N5 with 071e2e8, four of four runs |
| Nemo, WebView login | VERIFIED with WebKit | [Fixed in 071e2e8](../reports/NEMO_REQUESTS.md#logins-from-the-webview-were-refused), in `main` since 456edfa |
| Retro telemetry | VERIFIED | `tools/retro_qa.py`, loaded by the program of Retro |
| Retro on a VPS | UNTESTED | Server and agent exist in Retro. No access to a VPS |
| Building blocks | AUTOMATED_TESTED | 47 blocks in `src/listener/blocks.rs`, punches, cracks and seeds (`cracks.rs`, `farm.rs`), names compared with the item file of client 5.63. Two clients over UDP, crash, upgrade from format 2. Not seen in a client |
| Wureta | Inventory done | [42 features](../migration/WURETA_FEATURE_MATRIX.md), none migrated in this version |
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
2. W04, a registry of items filled from a verified Nemo release. Most of Wureta waits for
   it. `listener::blocks` is a first part with fixed IDs. Still missing: drops, clothing, and these blocks in trades and the market.
3. Kelp's exporter: tiles that change.
4. Ingestion of Retro on Linux in a container, before a VPS.

## Waiting for the owner

| What | Why |
|---|---|
| Look at `/menu`, profile, trade and store in the client | They use controls that Kelp never sent before |
| Build with the new blocks in the client | Their look, walking past plants, jumping through platforms, and the icon of the new store tab |
| Prices of the blocks | 3 to 15 test credits for ten, chosen without the owner. New players have 100 and earn only by trading |
| Try `/warp` in the client | It gets a new map without the world menu in between. Wureta does the same, but nobody has seen it with Kelp |
| May the list of dialogs be published? | It describes the private repository of Wureta |
| Look at the new terrain, and [observations](../qa/OWNER_OBSERVATIONS.md) | Only a person can |
| [Decisions about Wureta](../migration/WURETA_FEATURE_MATRIX.md#decisions-for-the-owner) | Origin of the code, currencies, casino, payments |
| Access to a VPS | Deployment of Retro |
