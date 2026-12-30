# Sewing

Part of features W13 and W20, written on 2026-12-31. State: verified by programs, not seen in a
stock client. Needs the switch for blocks.

Three pieces of cloth with the right stitches make clothes, bunting and awnings. 104 patterns need
only things that players can get, and 92 of their results are clothes that nobody could have before.

1. Use a bolt on a Sewing Machine (3354, 200 gems). The first piece has the normal stitch.
2. Use the next bolt and choose its stitch. Do the same with the third.
3. The result is in the bag. Pieces that belong to no pattern become a Patchwork Mess, a cape.

- **Bolts**: ten kinds of silk, floral silk and woven wood from the store, five for 20 or 25
  gems, `/find cloth`. Four wool of a [sheep](PROVIDERS.md) become a wool bolt in the machine.
- **Stitches** come with the level: Straight 1, Zigzag 2, Overcasting 4, Saddle 6, Blind 8,
  Locking 10, Triple Stretch 12.
- **The pattern book** opens with the wrench, for everyone. With pieces in the machine it only
  shows what goes on from there.
- **A punch** gives the pieces back. An empty machine breaks like any block.
- **Who**: whoever may build there.
- **Experience**: 15 for each result, nothing for a mess.

The store does not sell what comes out of a machine. Its price is 0, and `store_price` knows nothing
without a price. Bunting, awnings and knots always come back when they are broken.

## Storage and packets

The tile keeps the pieces (`sewing`). A piece leaves the bag when it goes in, and the result is made
with the third one, each in one journal entry with the tile. Spinning wool changes no tile, so it
is a transaction of its own.

Clients read kind 32: the number of bolts and their items.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Keeps the pieces with the player, in memory | In the machine | Whoever logs out loses their cloth there |
| A new stitch with a chance of 2% after 10 to 600 results, forgotten at logout | By level | Everyone knows what comes next |
| No list of patterns | A book | 104 combinations of 12 bolts and 7 stitches cannot be guessed |
| A wrong piece is lost | A punch takes it out | - |

## Not built yet

Country Flag, bait and the leash of silkworms, which need features of their own, and repairing a broken
tea basket. Silkworms, which make silk, and paint.
