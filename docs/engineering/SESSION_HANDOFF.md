# Handoff

2026-12-30. Version 0.9.0-dev, branch `v0.9`, local commits after 567a487 are not pushed.
0.9.0-beta is not declared. Read this first, then `git status` and the
[audit](../reports/FOUNDATION_AUDIT.md#before-090).

## State

| Area | State | Evidence |
|---|---|---|
| Kelp, automated | VERIFIED on macOS | 257 tests, Clippy with and without PostgreSQL, `listener_qa.py`, `world_qa.py` |
| Kelp on Linux | VERIFIED for 567a487 only | CI. Later commits were not pushed |
| New terrain | IMPLEMENTED | 200 worlds checked for steps, caves and distance of rocks. The owner rejected two earlier versions and has not judged this one |
| Stock client 5.63, macOS | PARTIAL | The owner logged in, entered KELP and moved. Results for each row of the checklist are not recorded |
| Nemo, logout | VERIFIED | N1 to N5 with 8c57d61, late logout with 8e23e71 and 8c57d61 |
| Nemo, WebView login | FAILED | [Every login refused since 8c57d61](../reports/NEMO_REQUESTS.md#open-logins-from-the-webview-are-refused). One word fixes it, tested in a copy |
| Retro telemetry | VERIFIED | `tools/retro_qa.py`, loaded by the program of Retro |
| Retro on a VPS | UNTESTED | Server and agent exist in Retro. No access to a VPS |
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

1. After Nemo has the change: WebKit, N1 to N5, then propose 0.9.0-beta to the owner.
2. W04, a registry of items filled from a verified Nemo release. Most of Wureta waits for
   it. The start is `items` and `integrations::registry`, both not connected yet.
3. Kelp's exporter: tiles that change.
4. Ingestion of Retro on Linux in a container, before a VPS.

## Waiting for the owner

| What | Why |
|---|---|
| Permission to push `v0.9` | CI on Linux for the new commits |
| The change in Nemo | Its maintainer works in that checkout, so nothing was changed there |
| Look at the new terrain, and [observations](../qa/OWNER_OBSERVATIONS.md) | Only a person can |
| [Decisions about Wureta](../migration/WURETA_FEATURE_MATRIX.md#decisions-for-the-owner) | Origin of the code, currencies, casino, payments |
| Access to a VPS | Deployment of Retro |
