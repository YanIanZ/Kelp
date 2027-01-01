# Silkworms

Part of feature W13, written on 2026-12-31. State: verified by programs, not seen in a stock
client. Needs the switch for blocks.

A Silkworm (3316, 150 gems) lives on a tile. Whoever may build there cares for it, and everyone can
look at it with the wrench.

1. Place it. It has food and water for a day.
2. Use food and a Water Bucket on it every day. Both last a day each, and two days at most.
3. After two days it is grown. Then a punch takes 1 to 10 threads from it, once a day.
4. Four threads of a color become a silk bolt in a [sewing machine](SEWING.md).

- **Color**: a new one is grey. Each meal takes it a quarter of the way to the color of the food, and
  its thread has the closest of nine colors. Gruel keeps the color. The page lists the food.
- **Illness**: without food or water it falls ill, and gives no thread. Feed it, give it water, then use
  an Antidote. After two days of illness it dies. Green Beer makes it ill at once.
- **Age**: it is old after 15 days and dies after 20. A Silkworm Soul brings it back as a grown one.
- **Spike Juice** makes the next harvest a full one with 10 threads.
- **A toy** makes it dance for three seconds. One of ten games breaks the toy.
- **A leash or a saddle** on a grown, healthy one takes it from the tile, and leaves a worm of its color to
  walk with or to ride on.
- **Name**: the page lets whoever may build there change it.
- **Limits**: 40 in a world. A harvest gives 10 experience.

| What | From |
|---|---|
| Antidote, Silkworm Toy, Spike Juice, Bubble Gum, Sweet Lollipop | The store, `/find silkworm` |
| Water Bucket | Trees, and the well of the [providers](PROVIDERS.md) |
| Silkworm Leash | Sewing: red, grey with a Locking and black with a Saddle Stitch |
| Silkworm Saddle | [Laboratory](CHEMISTRY.md): 1 Silkworm Leash, 2 Steel Block, 5 of redwood (888) |
| Silkworm Soul | Laboratory: 10 white Silk Thread, 5 Honey, 1 Synthetic Chemical |

## Storage and packets

The tile keeps its times, color and name (`worm`), so it lives and dies while the server is down.
What it eats and gives changes in one journal entry with the tile.

Clients read kind 31: dead, name, age, time since the harvest, dance, food, water, color and illness.
They count on by themselves. Tests set `KELP_QA_WORM_DAY` to shorten its days.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| An Antidote works on a hungry worm, which is ill again at once and can die of it | It asks for food and water first | The cure was lost |
| A dead one that is broken comes back as a new one | It leaves nothing | Nobody would need a Soul |
| Thread has no use | It becomes bolts | - |
| Food for purple and green comes from events | Sweets from the store | Nobody could get these colors |
| The Soul needs mooncakes, the saddle leather | Recipes of Kelp | They come from events |
| No page, and a name by chance | A page with times, food and a name to choose | - |

## Not built yet

Food that comes from events. The page is as old as the moment it was opened.
