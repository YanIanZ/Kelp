# Missions

Part of W31. `/missions`, or the tile in the player menu, lists all of them with their counts.

| Mission | What it takes | Reward |
|---|---|---|
| First Furrow | Break 3 blocks, plant a seed, harvest a ripe tree. Runs by itself for everyone | 10 gems |
| Garden Keeper | After First Furrow: plant 20 seeds, harvest 20 trees, sell 10 goods in a vending machine | 60 gems and a [title](PERSONA.md) |
| A Day in the Field | After First Furrow, new every day at 0:00 UTC: break 40 blocks, harvest 8 trees | 12 gems |
| A Gardener's Start | Tutorial branch: plant a seed. One of the two branches only | 10 gems |
| A Builder's Start | Tutorial branch: break a block. One of the two branches only | 10 gems |

## Tutorial branches

`tutorial-grow` and `tutorial-build` are the two branches of the tutorial. A player picks one
with `/mission start`. The other one stays closed for good, also after a restart. A player who
has begun a branch keeps no starter pack for coming back: the pack is paid once per account.

`/mission start NAME`, `/mission claim NAME` and `/mission drop NAME` do the same as the buttons.
Giving up forgets the counts.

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

## Achievements and the collection

`/achievements` (also `Achievements` in the player menu, and `/collection`) lists what a player has
come by and what they have earned, and the ten newest discoveries with where each came from.

| Achievement | What it takes | Reward |
|---|---|---|
| First Seed | Come by a seed, item 3 | none |
| First Stone | Come by stone, item 2 | none |
| First Tree | Come by wood, item 10 | none |
| Young Collector | Come by 5 different things | 5 gems |

- **Coming by a thing** is a break, a harvest, a catch, or a purchase. Selling it is not, and
  neither is taking a block out of the bag and putting it down. A thing already in the collection
  is only moved, never come by a second time. The tools nobody can lose, items 18 and 32, are not
  counted.
- **The record** is `kelp-collections` in the ledger's own storage, with at most 2048 entries and
  256 kept discoveries per account, written every five seconds and at once after a new
  achievement. Entries carry `#[serde(default)]`, so a record written before this feature reads.
- **Reward:** paid once for a player and an achievement, with the fixed key
  `achievement:{account}:{id}`. `Known` means it was paid before the server stopped, and only the
  note was lost.
- **Backfill:** a bag that was stored before collections existed is filled in the next time the
  account enters a world, each item once, with no reward. A second login over the same bag adds
  nothing.

## Different from Wureta

Names, texts, counts and rewards are Kelp's own. Wureta has quests of roles, achievements and
goals of a week with items. Kelp has no roles; achievements and the collection are its own.
For events see [EVENTS](EVENTS.md).
