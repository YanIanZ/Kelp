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
| Blocks and trees | What they leave lies where they were. The chances are as before |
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
| Item 1424 and 5816 cannot be dropped | Only what the item file calls untradable | Not decided |

## Gems

| | Rule |
|---|---|
| Source | Ripe trees: 0 up to a quarter of the rarity of the block, at least up to 1 |
| Piles | 100, 50, 10, 5 or 1, for which clients have pictures. Gems within 16 pixels are changed into the fewest piles |
| Taking | A whole pile. In one entry its items are destroyed and the money is made. There is no receipt, the change of the ground is the evidence |
| Full | At 1,000,000 gems a pile stays where it is |
| Bag | Gems are items only on the ground. No bag, trade or command holds them |

Wureta has a table with the most gems for each item, which is not used here. For the blocks
that were compared, it follows the rarity closely: 8 has 2, 16 has 4, 40 has 11, 100 has 26.

**Blocks leave no gems, and that is for the owner to decide.** In Wureta most broken blocks are
lost and leave gems instead. In Kelp a block always comes back, so placing and breaking one
would pay for ever. Even if blocks were lost, a block of rarity 100 costs 2 gems in the store and
would leave 12 on average. Both the loss of blocks and the prices have to change together.

Not built: trash for gems, gems from events and pets, the bonus of a world, drops edited by operators, fish by weight, events that take
drops. Every change writes the whole container of the ground, at most 512 stacks.
