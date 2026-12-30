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

## Open: sessions of idle players that end

`nemo_accept_qa.py --late` keeps one idle player for 16 minutes. On 30 December three of
four valid runs of 567a487 ended early, after about 6, 14 and 14 minutes. In the one that was
traced, Kelp wrote `authenticated_packet_rejected`, so Kelp closed it because of a packet.
The scripted client sends none by itself while idle.

| Tried | Result |
|---|---|
| Eight runs at once with ef166c6 or later, all suites beside them | All passed |
| Twelve idle players for 17 minutes, no Nemo | None closed |
| Idle players beside `listener_qa.py`, `world_qa.py`, `cargo test` and 24 logins | None closed |
| A stall of the machine | Unlikely. The slowest step in another server at that time took 64 ms |

Kelp now logs the kind of error and the size of such a packet. Eight traced runs of the old
commit were started at 15:41 to see whether it still happens there. Until it is explained,
it counts as open. In logs of real clients the same line appears once after a handoff,
for the connection that was left. That is harmless.

## Next

1. Read the traced runs of the old commit.
2. After Nemo has the change: WebKit, N1 to N5, then propose 0.9.0-beta to the owner.
3. W04, a registry of items filled from a verified Nemo release. Most of Wureta waits for
   it. The start is `items` and `integrations::registry`, both not connected yet.
4. Kelp's exporter: tiles that change.
5. Ingestion of Retro on Linux in a container, before a VPS.

## Waiting for the owner

| What | Why |
|---|---|
| Permission to push `v0.9` | CI on Linux for the new commits |
| The change in Nemo | Its maintainer works in that checkout, so nothing was changed there |
| Look at the new terrain, and [observations](../qa/OWNER_OBSERVATIONS.md) | Only a person can |
| [Decisions about Wureta](../migration/WURETA_FEATURE_MATRIX.md#decisions-for-the-owner) | Origin of the code, currencies, casino, payments |
| Access to a VPS | Deployment of Retro |
