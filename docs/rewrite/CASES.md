# Blocks that hold goods

Part of features W10 and W12, written on 2026-12-31. [Mannequins](#mannequins) came last. State: verified by programs, not seen in a
stock client.

| | Display Block | Display Shelf | Donation Box, Holiday Gift Box |
|---|---|---|---|
| Items | Action 61 | Action 83. Players stand on it | Action 47 |
| Holds | 1 item | 4 items | 20 gifts of up to 200 |
| Who puts in | Owner and co-owners | The same | Everyone, 3 gifts each at a time |
| Who takes out | Owner and co-owners | The same | The same |
| How | Use an item on it | The same | The same, then a question for the number and a note |
| The wrench | Shows what is there, to everyone | The same | The owner reads gifts and notes. Others see how many there are |

- **Gifts** need a rarity of 2 or more. Everyone in the world hears who gave what. Whoever is muted
  cannot give. The last ten are thanked by name on the page.
- **Notes** are only for the owner and co-owners.
- **Breaking** one needs it to be empty. The same goes for `/fill` and anything else that changes
  tiles: `World::preview` refuses a change after which no tile names the container. Moving an area
  can carry it along.
- **Without an owner** a world keeps nothing, because everyone could take it.

## Mannequins

Action 49: the mannequin and four with faces. Players walk past them, and walls go behind them.

| What | How |
|---|---|
| Dress | The owner or a co-owner uses clothes on it. It wears one thing in each of the nine places. What was there comes back to the bag |
| Undress | A punch takes off what was put on last. The wrench takes off one thing or everything |
| Sign | Up to 128 characters, with the wrench. It stays when the clothes go |
| **Swap** | New in Kelp. One button exchanges everything the player wears with everything it wears |
| Others | Read with the wrench what it wears and what its sign says |

A swap is one journal entry. If one thing is missing or the bag has no room, nothing moves.

## Storage and packets

The goods are in a container of the ledger (`Chest`), so they count in the totals that recovery
compares. The tile names it as long as something is in it. Bag, container and the list on the tile
(`case`) change in one journal entry. An empty container is used again.

`.kwrld` files leave containers out, so a copy of a world has empty blocks and creates no goods.

| | Bytes after the flag 0x00010000 |
|---|---|
| Display Block | Kind 23, then the item as 4 bytes |
| Display Shelf | Kind 43, then four items of 4 bytes |
| Mannequin | Kind 14, the length of the sign as 2 bytes, its text, 0, the color as 4 bytes, then hair, shirt, pants, feet, face, hand, back, mask and neck with 2 bytes each |
| Donation box | An empty sign. With gifts also the flag 0x00400000 |

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Whoever has access takes items from shelves | Owner and co-owners | Builders could take what others put there |
| Breaking a display block gives its item to whoever breaks it | Refused while something is in it | One rule for all of them |
| One visitor can fill a box alone | 3 gifts each | Others could give nothing |
| Everyone hears who took what | Only whoever took it | Nobody else is concerned |
| A question before clothes go on a mannequin | None | One punch takes them off again |
| The items of a shelf are chosen in a list | Used on it | Kelp's dialogs have no such list yet |

[Vending machines](VENDING.md) have a page of their own, and [storage boxes](STORAGE.md) as well. Not built: colors of mannequins. An item that only moves on screen, as in
Wureta, is not sent.
