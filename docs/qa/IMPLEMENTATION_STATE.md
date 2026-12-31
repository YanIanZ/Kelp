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

## Next, in this order

1. **R08** calendar and events; **R12.02**; **R06**; **R04.03**; **R10.03**; **R09**; **R03**; **R13**.
2. D001 to D128, E01 to E24 and X01 to X07 have no rows of their own yet.
3. X06: 10, 100 and more active players.

## Waits for the owner

- Checks F35 to F50 in a stock client, with sound, see the [checklist](MANUAL_CLIENT_CHECKLIST.md).
- The bank in R05.04, payments and the casino.
- Any push, merge, tag or release.
