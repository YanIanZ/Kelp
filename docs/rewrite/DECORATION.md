# Tools that change how a tile looks

Part of feature W21, written on 2026-12-31. State: verified by programs, not seen in a stock
client. Needs the switch for blocks. `/find tool` lists what the store sells.

| Tool | What it does |
|---|---|
| Seven Paint Buckets | Red, yellow, green, aqua, blue, purple or charcoal for block and wall, with a Paintbrush in the hand |
| Paint Bucket - Varnish | Takes the paint off |
| Block Glue | The blocks around it look as if they were attached to it. Once more takes it off |
| Enchanted Spatula | Turns a block around that has two sides |
| Pocket Lighter | Sets a tile on fire, up to 150 in a world |
| Water Bucket | Puts the fire out, or fills an empty tile with water for [fishing](FISHING.md) |
| Grow Spray Fertilizer, Deluxe, Lunar Spice and Ultra | A tree gets an hour, a day, three days or a month older |

Blocks with two sides also look where the player looks who places them.

## Rules

- Only those who may change objects there can use them. A spray helps a tree, so anyone may use it.
- What a tool would not change is refused, and nothing is used up.
- The look goes with the block that is broken or replaced. A sign, a machine or a switch keeps it while it is used.

## How it is kept

Seven spare bits of a tile, 8 to 14, hold red, green, blue, turned, glued, burning and wet. They are stored
like the block itself, also in `.kwrld`. `decor::drawn` translates them into the flags of clients:
`0x20000000`, `0x40000000`, `0x80000000`, `0x00200000`, `0x08000000`, `0x10000000` and `0x04000000`. No bytes follow.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Anyone sets anything on fire | Only those who may build there | It is their world |
| Painting can drop paint, seeds and gems | It only paints | Painting back and forth would make gems |
| Yellow, aqua and purple are not always recognized as painted already | Every color is | A mistake in the order of its checks |
| Provider Spray | Not there | It is no item of the game |

## Not built yet

Fire that spreads and firefighters, the Door Mover, because worlds have their entrance in the
middle, and the Lock Mover, because a world is owned without a block for it.
