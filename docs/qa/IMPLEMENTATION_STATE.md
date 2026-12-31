# State of the assignment R01 to R15

Started on 2026-12-31 in the worktree `Kelp-next`, branch `engineering/comfort-1.7`.

| | |
|---|---|
| Before | fab1285, Comfort 1.7 at 53ce424, 415 tests, 40 scenarios |
| Now | Comfort 1.8 at 511cea4, 433 tests, 42 scenarios |
| Matrix | [feature-matrix.csv](feature-matrix.csv), two rows for each of the 60 IDs |
| Sounds | [audio-qa.md](audio-qa.md) |
| Videos | [footage.csv](../research/footage.csv), [observations.jsonl](../research/observations.jsonl) |

## Done

1. Comfort 1.8. A database written with 1.7 is taken over, checked with a real build of fab1285.
2. **R04.** The library lost seeds and harvests in a crash, shown by a test that failed at four
   places of the log. Both are one commit now. The server was never affected, because its
   ledger stores tile and bag together.
3. **Pilot**, `world_qa.py garden`: plant, harvest, sell, refuse an old price and show the new one, buy
   once, finish a mission, take the reward once, wear the title, one sound, a late visitor, and
   a killed server.
4. [Missions](../rewrite/MISSIONS.md) and the first title that is not for a level.
5. **R13.01, E01.** One effect can have several sources, each with its own end. In the library only. The
   server keeps clothes, potions and meals apart already.
6. **R05.04** [mail](../rewrite/MAIL.md) with goods, `world_qa.py letters`. The bank waits for the owner.
7. **R14.03, R14.04** [backups](../engineering/PERSISTENCE_STATUS.md#backups) while the server runs, and a
   restore into a new directory. `world_qa.py garden` starts a second server from one.
   `tools/disk_qa.py` fills a real disk image.
8. **R02.02** [access to an area for a time](../rewrite/LOCKS.md). **R11.03** one appeal for each
   sanction, `/restrictions`, `/appeal` and `/decide`. Banned accounts cannot get in, so they
   have to ask outside of the game. **R15.03** two lines in front of the login,
   `src/listener/lines.rs`: at most 16 wait in each, and one password is checked after at most
   three tokens.
9. **R01.01** favorite worlds and **R10.02** [outfits](../rewrite/PERSONA.md#favorite-worlds-and-outfits).
10. A regression run under heavy load found that the server ended when its network helper was
   silent for 4 seconds. It is 20 now, and `crash_qa.py` stops the helper for 6 seconds.
11. **R01.04** [codes](../rewrite/CODES.md).
12. 46 of 50 videos, still pictures of the first 50 seconds. Four from Dailymotion did not play. No
   sound was heard. No pictures were kept.
13. **R07.01** [guilds](../rewrite/GUILDS.md) membership, ranks, expiring invites, leadership transfer,
    guild chat, stale-page guild ID checks, group-wide notifications, and dialog pages (`/guild`, `world_qa.py guilds`).
14. **R07.02** [guild vault](../rewrite/GUILDS.md) rank-based withdrawal policy, atomic ledger deposits
    and withdrawals with idempotent keys, persistent vault state & receipt log (`/guild vault`,
    `/guild vault log`), backpack/vault pickers, monotonic guild serials, and dissolve guard when
    non-empty.
15. **R07.03** [guild contributions](../rewrite/GUILDS.md) atomic item donations (`/guild contribute`),
    points for broken blocks and harvested trees, milestones (100/1,000/5,000/20,000),
    top contributors display, guild-switch cycle freeze, and crash-safe startup reconciliation.

16. **R07.04** cycles, `/guild leaderboard`, `/guild settle` for operators and `/guild claim`, paid once.
17. **R08.01 to R08.04** [events](../rewrite/EVENTS.md): calendar, order of overlapping events, packs with
    versions, closing after the server was off. Scenario `fairs`.
18. **R04.03** diary of splices and **R03.03** [steam](../rewrite/STEAM.md), see `CARBON_REPORT.md`.

## Next, in this order

Four agents work side by side, each on its own branch from this commit.

1. **KELP-01:** R03.01 and `.kwrld` for new blocks.
2. **KELP-02:** R06.01 to R06.04, R09.01 to R09.04.
3. **KELP-03:** R05.04 without a bank, R01.03, R10.03, the rest of R12.02, R13.01 to R13.04 with E01 to E24.
4. **KELP-04:** D001 to D128, X01 to X07, broken input, rights, R11.04, R15.03, R15.04.

## Waits for the owner

- Checks F35 to F50 in a stock client, with sound, see the [checklist](MANUAL_CLIENT_CHECKLIST.md).
- The bank in R05.04, payments and the casino.
- Any push, merge, tag or release.
