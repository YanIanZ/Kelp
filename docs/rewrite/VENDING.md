# Vending machines

Part of feature W12, written on 2026-12-31. State: verified by programs, not seen in a stock
client. Needs the switches for blocks and for the market.

| | Vending Machine | DigiVend Machine |
|---|---|---|
| Item | 2978, 150 gems | 9268, 250 gems, or an upgrade for 100 |
| Sells | One kind of item, up to 4,000 of it | The same |
| Found | By whoever walks past | Also with `/shops`, from every world |

- **Filling**: the owner of the world or a co-owner uses an item on it and says how many.
- **Price**: gems for a pack of 1 to 200 items. A price of 0 stops the sale.
- **Buying**: the wrench shows price, stock and how the price compares with the store. Buyers choose
  how many packs and are asked once more. An offer that changed meanwhile is refused.
- **Gems** go to the owner of the world at once, also while away. Nothing has to be fetched.
  Buyer and owner read what was sold and hear a till, once the sale is stored.
- **Sold out** machines remember item and price, so they only need to be filled again.
- **The last ten sales** with names are for the owner and co-owners.
- **Breaking** one needs it to be empty. It always comes back, because the item file says so.
- **`/shops NAME`** lists DigiVends with something to sell, the cheapest of each item first. A press
  goes there. Worlds that the player may not enter are left out.

## Storage and packets

The goods are in a container of the ledger, as for [other blocks with goods](CASES.md). Gems, goods and
the list on the tile (`vend`) change in one journal entry. A copy of a world has empty machines.

`/shops` searches only worlds again that changed since the last time.

Clients get the flag 0x00010000, with an item also 0x00400000, then kind 24, the item as 4 bytes and
a price as 4 signed bytes. Below zero it is the number of items for one. Kelp sends the price of a
single item if that is a whole number, or else the items for one gem, or else 0. **To check in a
client:** it may write "World Locks" beside the number.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Prices in World Locks, per item or per lock | Gems for a pack | Kelp has one currency. A pack covers both ways |
| The machine keeps what it earned until somebody takes it | Paid to the owner at once | Whoever had access could take it |
| Sold out machines forget item and price | They remember both | Filling again is one step |
| Everything in the bag goes in | The owner says how many | |
| Compared with the last sales | Compared with the store | A few sales between friends could move it |
| A DigiVend counts in the same world | Found from every world | New gameplay: shops far from the entrance get customers |

Not built: the checkout counter, the buying machine, `/setvend`, `/clearvend` and `/setpricevend`.
