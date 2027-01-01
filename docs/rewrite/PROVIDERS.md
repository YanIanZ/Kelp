# Providers

Part of features W07 and W08, written on 2026-12-31. State: verified by programs, not seen in a
stock client. Needs the switch for blocks.

Animals and machines that give something again and again. Punch one that is ready, and its goods
lie on the ground. It stays and starts anew.

| | Item | Gems | Every | Gives |
|---|---|---|---|---|
| Cow, Buffalo | 866, 1044 | 120 | 6 hours | 1 or 2 Milk |
| Chicken | 872 | 80 | 6 hours | 1 or 2 Egg |
| Science Station | 928 | 150 | 4 hours | A chemical: G 5, R 4, P 3, Y 3, B 2 times of 17 |
| Coffee Maker | 1632 | 100 | 6 hours | 1 Coffee |
| Well | 2798 | 100 | 6 hours | 1 or 2 Water Bucket |
| Sheep | 3888 | 120 | 6 hours | 1 to 3 Wool |
| Tea Set | 5116 | 100 | 6 hours | 1 Tea |

- **Waiting**: up to three harvests wait for a player who is away.
- **Who**: whoever may build. The wrench tells everyone when it is ready.
- **Breaking** one that is not ready takes the usual punches.
- **Seeds**: cow, chicken, buffalo, station and coffee maker have them, like other blocks. The
  others always come back.
- **Goods** are items to hold. They can be dropped, traded, sold and stored, but not bought from
  the store. Milk, eggs and water go into [the oven](KITCHEN.md), coffee and tea can be drunk. Wool
  becomes cloth for [sewing](SEWING.md). Chemicals are for
  [chemistry](CHEMISTRY.md).

## Storage and packets

The tile keeps the time of the last harvest, like that of a tree. Nothing runs in between, and the
hours count while the server is down.

Clients get the flag 0x00010000, then kind 9 and the seconds since then as 4 bytes. They read them
even without the flag. They draw how ready it is by the time of the item file, which is a whole
day for most. So Kelp sends the same part of that time.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| One harvest waits | Three | Whoever sleeps eight hours loses nothing |
| The item file is changed for shorter times | The seconds are scaled | Clients keep the file that Nemo gives them |

Not built, because what they give has no use here yet: Tackle Box, Surgical Tool Bag, Star Tool
Droid, Balloon Filling Station, Awkward Friendly Unicorn, the eggs that hatch, the machines of
other creators and those of events. The ATM Machine waits for a daily limit for each account.
