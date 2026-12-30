# What the owner can record next

Kelp and Retro can be tested by programs. What a stock client shows and how the reference
behaves can only be observed by a person. Order by how much work waits for it.

## 1. Kelp with a stock client

Write date, client version and result into the [checklist](MANUAL_CLIENT_CHECKLIST.md).
Use a throwaway account. For research data start Kelp with `KELP_RETRO_DIR` and
`KELP_RETRO_ORIGIN=live`, see [configuration](../../CONFIGURATION.md#research-telemetry).

| # | Do | Note |
|---|---|---|
| K1 | Enter three worlds with new names | Look of hills, rocks, caves, lava. Screenshots of what is wrong |
| K2 | Walk, jump, climb and fall for five minutes | Does the player snap back? When? |
| K3 | Dig 20 blocks, place 10, buy two packs | Are bag and credits right at once? |
| K4 | Stay in a world for 20 minutes without a key | Time of a disconnect, if there is one |
| K5 | Leave, quit the client, start it again | Is a password asked? |

## 2. Reference behavior, by normal play

Record with `retro record`, following the
guide of Retro (`RETRO_RESEARCH_READINESS.md`). One behavior in each session,
20 tries, **three sessions on different days**. Never use a password of the reference on a
private server, or the other way round.

| # | Behavior | From, to | Kelp needs it for |
|---|---|---|---|
| R1 | Hits until dirt and rock break | first hit, block gone | W07 |
| R2 | Time until damage on a block heals | last hit, whole again | W07 |
| R3 | What a broken block leaves behind, and how often | block gone, item appears | W07, W09 |
| R4 | Distance and time of picking up an item | touch, item in the bag | W09 |
| R5 | Full bag and an item on the ground | touch, what happens | W09 |
| R6 | Planting and growth of one kind of seed | planted, ready | W08 |
| R7 | Harvest: how many blocks and seeds | punch, items | W08 |
| R8 | Reach for punching and placing | tiles away, works or not | W07 |

Numbers refer to the [feature matrix](../migration/WURETA_FEATURE_MATRIX.md).

## 3. State of the evidence

| | |
|---|---|
| Official observations | None recorded, so nothing is confirmed |
| Quarantined | 40 captures. They stay closed until source, method and permission are written down with `retro capture-describe` and decided with `retro capture-decide` |
| Telemetry from Kelp | Sessions, menus, worlds, movement, bags, balances, step times |
| Missing in telemetry | Tiles that change, objects, chat (left out on purpose) |
