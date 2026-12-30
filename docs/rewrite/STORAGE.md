# Storage boxes

Part of feature W12, written on 2026-12-31. State: verified by programs, not seen in a stock
client. Needs the switch for blocks.

| | Item | Gems | Places |
|---|---|---|---|
| Storage Box Xtreme - Level 1 | 6286 | 100 | 20 |
| Level 2 | 6288 | 200, or an upgrade for 100 | 40 |
| Level 3 | 6290 | 400, or an upgrade for 200 | 90 |
| Safe Vault | 8878 | 200 | 20 |
| Dynasty Vase | 10584 | 150 | 20 |

A place holds up to 200 of one item.

- **Storing**: the owner of the world or a co-owner uses an item on a box and says how many.
- **Opening**: the wrench shows what is inside, ten items on a page, with a search. A press on an
  item asks how many to take. The page comes back after every move.
- **Put in more of what is here** moves everything from the bag that the box has already. One of
  each thing that the player wears stays.
- **Take everything that fits** empties a box, or as much of it as the bag can hold.
- **Upgrades** keep what is inside.
- **The last ten moves** with names are on the page, so that owners see what co-owners took.
- **The Safe Vault** opens only for the owner of the world, not for co-owners.
- **Breaking** one needs it to be empty. It always comes back, because the item file says so.

## Storage and packets

The goods are in a container of the ledger, as for [other blocks with goods](CASES.md). Unlike
those, the tile has no list of them, only the last moves (`locker`). The container grows to the
places of the box when something is put in. Bag, container, gems and tile change in one journal
entry. A copy of a world has empty boxes.

Clients get the flag 0x00010000, then kind 54 and an empty text of 2 bytes for its length, or
only kind 74 for the Safe Vault. They read these bytes even without the flag, so a tile without
them would crash the client. Wureta has no such bytes and hides these blocks instead. Nobody
can see from outside whether something is in a box.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Whoever has access opens a box | Owner and co-owners | Builders could take what others put there |
| A password and a recovery answer for the Safe Vault, both readable in the file of the world | The account of the owner is the key | Nothing to forget, to guess or to steal |
| One item at a time | Also all of a kind that is there, and everything at once | Sorting a full bag takes one press |
| Another level is another block | An upgrade | Nobody has to empty a full box first |
| Nobody knows who took something | The last ten moves | |
| `sbox1`, one list for all boxes of a world | A container for each | A mistake in one cannot touch the others |

Not built: the Untrade-a-Box, because Kelp has no goods that cannot be traded. The Minecraft
Storage is a made-up item and stays out.
