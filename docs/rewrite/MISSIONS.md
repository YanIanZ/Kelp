# Missions

Part of W31. `/missions`, or the tile in the player menu, lists all of them with their counts.

| Mission | What it takes | Reward |
|---|---|---|
| First Furrow | Break 3 blocks, plant a seed, harvest a ripe tree. Runs by itself for everyone | 10 gems |
| Garden Keeper | After First Furrow: plant 20 seeds, harvest 20 trees, sell 10 goods in a vending machine | 60 gems and a [title](PERSONA.md) |
| A Day in the Field | After First Furrow, new every day at 0:00 UTC: break 40 blocks, harvest 8 trees | 12 gems |
| A Gardener's Start | After First Furrow, one of two ways: plant 5 seeds, harvest 5 trees | 20 gems |
| A Builder's Start | After First Furrow, the other way: place 25 blocks, break 10 | 20 gems |

## Two ways to go on

`tutorial-grow` and `tutorial-build` open after First Furrow. Whoever starts one cannot start the
other, also after it is finished and after a restart. Giving it up before the reward opens both
again. Coming back never brings a second starter pack.

## What players see without a page

At the entrance of a world a line names the next goal: a reward that waits, a mission under way,
or a new one. For First Furrow it is also in the middle of the screen. While playing, each step
of a short count is shown there, and each quarter of a count above five.

## Rules

- **Counting:** only what is stored counts. A sale that could not be saved is not a sale. Goods
  that are sold while their owner is away count as well.
- **Reward:** paid once for a player, a mission and a day. The payment has a fixed key in the
  [ledger](../engineering/PERSISTENCE_STATUS.md). If the server dies after the payment and
  before it is noted, the next claim finds the key and only adds the note.
- **Told once:** the line, the gems and one [sound](../qa/audio-qa.md) come after the payment is stored.
  Nobody else hears it, and a restart does not repeat it.
- **Counts** are written every five seconds, and at once after a start or a claim. A crash can lose
  the counts of these seconds, never a reward.
- **Title:** whoever has finished the mission may wear it. There is no second record that could
  disagree. So the objectives of a mission with a title must not get more or fewer entries
  without a migration, or its logs no longer fit.

Tests set `KELP_QA_QUICK_MISSIONS=1`, which divides all counts by ten.

## Different from Wureta

Names, texts, counts and rewards are Kelp's own. Wureta has quests of roles, achievements and
goals of a week with items. They need features that Kelp does not have yet: roles and
achievements with collections. For events see [EVENTS](EVENTS.md).
