# Vending machines

Part of feature W12, written on 2026-12-31. State: verified by programs, not seen in a stock
client. Needs the switches for blocks and for the market.

| | Vending Machine | DigiVend Machine |
|---|---|---|
| Item | 2978, 150 gems | 9268, 250 gems, or an upgrade for 100 |
| Sells | One kind of item, up to 4,000 of it | The same |
| Found | By whoever walks past | Also with `/shops`, from every world |

- **Filling**: the owner of the world or a co-owner uses an item on it and says how many.
- **Price**: World Locks per item, or items per World Lock, as in the original. 0 stops the sale.
  If both boxes are ticked, the newly ticked one counts, because clients do not untick the other.
- **Buying**: the wrench shows price and stock. Buyers choose how many and are asked once more. An
  offer that changed meanwhile is refused.
- **World Locks** wait in the machine until the owner or a co-owner collects them, so it also sells
  while the owner is away or has a full bag. It holds up to 20,200. Buyer and owner read what was
  sold and hear a till, once the sale is stored.
- **Diamond Locks** count as 100 World Locks. One is broken for the change if that is necessary. A tap
  on oneself with one of them changes 100 World Locks into a Diamond Lock, or back.
- **Sold out** machines remember item and price, so they only need to be filled again.
- **The last ten sales** with names are for the owner and co-owners.
- **Breaking** one needs it to be empty, also of World Locks. It always comes back, because the item file says so.
- **`/shops NAME`** lists DigiVends with something to sell, the cheapest of each item first. A press
  goes there. Worlds that the player may not enter are left out.

## Storage and packets

The goods and the World Locks are in a container of the ledger, as for [other blocks with goods](CASES.md).
Both and the list on the tile (`vend`) change in one journal entry. A copy of a world has empty machines.

`/shops` searches only worlds again that changed since the last time.

Clients get the flag 0x00010000, with an item also 0x00400000, then kind 24, the item as 4 bytes and
a price as 4 signed bytes. Below zero it is the number of items for one World Lock.

## Machines from before 2027-01-01

They sold for gems. They keep item and stock, but are not for sale until the owner sets a new price.
Their list of sales begins anew. Older servers cannot read a world with a new machine.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Sold out machines forget item and price | They remember both | Filling again is one step |
| Everything in the bag goes in | The owner says how many | |
| A DigiVend counts in the same world | Found from every world | New gameplay: shops far from the entrance get customers |

Not built: the checkout counter, the buying machine, `/setvend`, `/clearvend` and `/setpricevend`.
