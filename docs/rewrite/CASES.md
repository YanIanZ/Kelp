# Blocks that hold goods

Part of features W10 and W12, written on 2026-12-31. State: verified by programs, not seen in a
stock client.

| | Display Block | Display Shelf | Donation Box, Holiday Gift Box |
|---|---|---|---|
| Items | Action 61 | Action 83. Players stand on it | Action 47 |
| Holds | 1 item | 4 items | 20 gifts of up to 200 |
| Who puts in | Owner and admins | The same | Everyone, 3 gifts each at a time |
| Who takes out | Owner and admins | The same | The same |
| How | Use an item on it | The same | The same, then a question for the number and a note |
| The wrench | Shows what is there, to everyone | The same | The owner reads gifts and notes. Others see how many there are |

- **Gifts** need a rarity of 2 or more. Everyone in the world hears who gave what. Whoever is muted
  cannot give. The last ten are thanked by name on the page.
- **Notes** are only for the owner and admins.
- **Breaking** one needs it to be empty. The same goes for `/fill` and anything else that changes
  tiles: `World::preview` refuses a change after which no tile names the container. Moving an area
  can carry it along.
- **Without an owner** a world keeps nothing, because everyone could take it.

## Storage and packets

The goods are in a container of the ledger (`Chest`), so they count in the totals that recovery
compares. The tile names it as long as something is in it. Bag, container and the list on the tile
(`case`) change in one journal entry. An empty container is used again.

`.kwrld` files leave containers out, so a copy of a world has empty blocks and creates no goods.

| | Bytes after the flag 0x00010000 |
|---|---|
| Display Block | Kind 23, then the item as 4 bytes |
| Display Shelf | Kind 43, then four items of 4 bytes |
| Donation box | An empty sign. With gifts also the flag 0x00400000 |

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Whoever has access takes items from shelves | Owner and admins | Builders could take what others put there |
| Breaking a display block gives its item to whoever breaks it | Refused while something is in it | One rule for all of them |
| One visitor can fill a box alone | 3 gifts each | Others could give nothing |
| Everyone hears who took what | Only whoever took it | Nobody else is concerned |
| The items of a shelf are chosen in a list | Used on it | Kelp's dialogs have no such list yet |

Not built: mannequins, storage boxes, vending machines. An item that only moves on screen, as in
Wureta, is not sent.
