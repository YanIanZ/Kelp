# Farming and the seed diary

R04.01 to R04.03, updated on 2026-12-31. State: verified by programs, not seen in a stock client.

Seeds, trees and the seed diary need `KELP_QA_BLOCKS` and `KELP_QA_ITEMS`.

| Action | How |
|---|---|
| Plant | Use a seed on an empty foreground tile where you may place blocks |
| Splice | Use a second seed on an unripe tree that was not spliced yet |
| Inspect | Use the wrench on a tree to see when it ripens and which seeds were mixed |
| Harvest | Punch a ripe tree once. What it leaves falls on the ground |
| Seed diary | Seed Diary in `/profile` opens the book of the client. `/diary [NAME]` and `/splices` search what was mixed |

## Rules

- **Atomic edits:** planting, splicing and harvesting each change the tile and the backpack (or the
  ground) in one commit of the [ledger](../engineering/PERSISTENCE_STATUS.md). A failed or
  unconfirmed write changes neither.
- **Splicing:** both parent seeds must exist, the player must hold the second seed and have build
  rights on the tile, and the tree on the tile must neither be ripe nor already mixed. An invalid
  pair says above the player that the two do not mix, by name, without spending the seed.
- **Answers:** a stored splice shows the two seeds and the new tree above the player, with a sound. Only
  who mixed them sees and hears it.
- **Seed diary:** records each mixed recipe that a player discovers, once per resulting seed, with
  the two parent seeds in numeric order (`Dirt Seed + Rock Seed` and `Rock Seed + Dirt Seed` are the
  same entry). Up to 4,096 discoveries are kept per account, newest first, eight rows per page.
- **Search:** `/diary NAME` and the search box on the page accept multi-word names up to 30
  characters (such as `Cave Background`) and match the grown block or either parent seed.
- **Crash recovery:** the spliced tile carries its parent seeds and who mixed them in the same
  ledger commit as the spent seed. The diary document (`kelp-diaries`) is saved right after the
  commit, and a restart also reconciles any spliced trees in the worlds, so stopping the server
  between the two writes loses no discovery.

## Harvests

| | Farmable blocks | All others |
|---|---|---|
| Blocks in a ripe tree | 4 to 9, or 5 to 10 if the rarity is 1 | 1 up to the fruit drawn on the tree |
| One more | 2 percent | 2 percent |
| Fruit drawn on the tree | 1 to 6 | 1 to 4 |
| A seed as well | 21 percent | 21 percent |

Farmable are the 207 names in `src/listener/farmables.rs`, the list of Wureta: Dirt, Rock, Grass, Lava,
Laser Grid, Fish Tank, Chandelier and others. Meals can add one more.

## Compared with Wureta

Checked on 2027-01-01 against its code, its table of gems and the item file of client 5.63:

| | Result |
|---|---|
| Level and experience | The same: `50 * (level² + 2)` for the next level, a fifth of the rarity for each block |
| Most gems of a block | Of 1,038 blocks in both, 1,017 differ by at most one. The others are 15 Bountiful blocks, four lucky tokens, Fertile Soil Block and one made up by another server |
| What a broken block leaves | The same draws in the same order |
| Time to grow | Both take it from the item file |

## Different from Wureta

Damage at a block heals after the time in the item file, mostly eight seconds, because clients
mend the cracks they draw by the same number. Wureta waits for at least 30 seconds, so a block
there can break sooner than it looks.

Wureta sends a binary `OnSendSeedDiaryData` list for the client's RML window and modifies a copy
of the item file so the client hides unobtainable entries. Kelp never alters the item file and draws
its own paginated Seed Diary dialog showing only the splice recipes that exist on the server and
that the player has actually discovered.
