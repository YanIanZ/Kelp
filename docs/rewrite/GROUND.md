# Items on the ground

Feature W09, written on 2026-12-30. State: verified by programs, not seen in a stock client.

## Behavior

| | Rule |
|---|---|
| Drop | The button in the bag asks how many. Things land 24 to 31 pixels in front of the player and up to 15 lower. Not inside a wall, not on the white door |
| Join | Equal items within 16 pixels on both axes join, up to 200 or the largest stack of the item. The rest starts a new pile |
| Crowded | Where more than 20 piles lie within 16 pixels, players can only add to one of them |
| Limit | 512 piles in a world. After that nothing new can be dropped, and a block that would leave something does not break |
| Pick up | Touching is enough. The server takes its own position of the player: at most 5 tiles on both axes, with a way around walls |
| Full bag | As much as fits is taken, at most 200 of a kind. The rest stays |
| Who | Anyone, also in worlds of others. The question warns of that |
| Trash | Destroys for good, with a receipt. Fist and wrench cannot be dropped or trashed |
| Blocks and trees | What they leave lies where they were. See [what a broken block leaves](#what-a-broken-block-leaves) |
| Time | Nothing disappears by itself |

## Storage

The items are in a container of kind `World`, so the totals of the ledger include them.
Their places are part of the world. A drop, a pickup or a broken block is one journal entry
with bag, container, place and tile, so a crash leaves all of it or nothing. A start fails if
places and items do not belong together one to one.

Each pile has a number that is never used again. A late request can therefore not hit another
pile that got the same slot. `.kwrld` files and copies of worlds leave the ground out, because
what lies there would exist twice.

## Packets

| Kind | First number | Second | Value | Meaning |
|---|---|---|---|---|
| 14 | -1 | Who dropped it, or -1 | Item | New, with count and place |
| 14 | -3 | Object | Item | Another count |
| 14 | -2 | -1 | Object | Vanishes |
| 14 | Player | -1 | Object | This player took it |
| 11, from the client | | | Object | Touched |

Clients count new objects themselves, starting from the last number in the map packet. The
server gives a number out when it announces an object, which is after the object was stored.
Somebody who enters in between sees what was announced so far.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| The 1,501st drop deletes the oldest | The new one is refused | Nobody loses something without a trace |
| Bag and world are saved separately | One entry | A crash could double or lose items |
| Reach of 8 tiles, also from the position in the request | 5 tiles from the position of the server | A forged request cannot collect from afar |
| A position that is missing is not checked | Out of reach | The same |
| Blocks and small gems are lost if something lies near them already | They are not | Whoever does not tidy up would be punished without a word |
| Item 1424 and 5816 cannot be dropped | Only what the item file calls untradable | Not decided |

## Gems

| | Rule |
|---|---|
| Source | Broken blocks, and ripe trees: 0 up to a quarter of the rarity of the block, at least up to 1 |
| Piles | 100, 50, 10, 5 or 1, for which clients have pictures. Gems within 16 pixels are changed into the fewest piles |
| Taking | A whole pile. In one entry its items are destroyed and the money is made. There is no receipt, the change of the ground is the evidence |
| Full | At 1,000,000 gems a pile stays where it is |
| Bag | Gems are items only on the ground. No bag, trade or command holds them |

Wureta has a table with the most gems for each item, which is not used here. For the blocks
that were compared, it follows the rarity closely: 8 has 2, 16 has 4, 40 has 11, 100 has 26.

## What a broken block leaves

The owner decided on 2026-12-30 to follow Wureta. **A broken block is lost.** It leaves one of
these at most:

| | Chance |
|---|---|
| Itself | 8 percent of the blocks with any gems in them |
| Otherwise its seed | 38 percent less an eighth of the rarity, at least 21. 31 for [farmable blocks](FARMING.md#harvests) below rarity 30. Some blocks never leave one |
| Otherwise gems | 0 up to a quarter of the rarity, at least up to 1 |

This is true for walls, signs, doors and everything else that can be placed. Blocks that the
item file marks for it come back every time. Of the 813 only vending machines, storage boxes, weather machines, the Chemsynth Processor, anvils, silkworms and three providers do.

**Without an item file** the rarity is unknown. Blocks come back and leave no gems.

**Prices:** ten blocks cost at least 5 gems for each gem that one of them can leave, plus 3 to
15. That is more than breaking them brings on average, so the store cannot be used to make gems.
Trees bring more than that, but they take time. Ten blocks of rarity 4 to 7 cost 8 or 10, of
rarity 100 about 130.

Not built: trash for gems, gems from events and pets, the bonus of a world, drops edited by operators, fish by weight, events that take
drops. Every change writes the whole container of the ground, at most 512 stacks.
