# Chemistry

Part of feature W13, written on 2026-12-31. State: verified by programs, not seen in a stock
client. Needs the switch for blocks.

Chemicals of the [Science Station](PROVIDERS.md) go into two things: a laboratory mixes them, and a
Chemsynth turns them into a Synthetic Chemical, which the best recipes need.

## Laboratory

The Laboratory (912), the E-Z Cook Oven (952) and the Microwave (1472) do the same.

1. A punch opens it. Drop three kinds of ingredients into it.
2. The next punch closes it and mixes as often as the ingredients allow. What is left over stays.
3. The result lies inside. It can be picked up from beside it.

The wrench shows the recipes to everyone, and how much of each ingredient the reader has. 31 are in the
table, and those whose items the item file has are shown. Food from it is a small meal, for 5 to 15 minutes.

| Result | Needs |
|---|---|
| Dough, Bread, Blueberry Muffin, Pizza, Apple Pie, Cheeseburger, Fish Taco, Maki Roll, Tamago Sushi, Gruel, Chocolate Sprinkles Block | As in Wureta |
| Layer Cake Dress, Glowing Nose, six Anomalizing tools to wear | As in Wureta |
| Mysterious Synthoid | 5 Synthetic Chemical, 20 P, 20 B |
| Radioactive Synthoid | 5 Synthetic Chemical, 20 R, 20 Y |
| Unearthly Synthoid | 5 Synthetic Chemical, 20 Y, 20 G |
| Haunted Synthoid | 5 Synthetic Chemical, 20 G, 20 B |
| Synthetic Oculum | 3 Synthetic Chemical, 10 R, 10 B |

Five more need something from the [forge](FORGE.md), and two are for [silkworms](SILKWORMS.md). The store does not sell clothes that a recipe makes.

## Chemsynth

A Chemsynth Processor (4430, 250 gems) needs ten Chemsynth Tanks (4432) in a row to its right. The
wrench on any of them opens its page. Whoever has 5 of each chemical can start, and keeps them.

Each tank then shows its chemical, and in a small square the one it wants. Five tools, 60 gems
each, change the tanks. A use takes one chemical like the one in the tank, and the tool stays. A use that
changes nothing is free.

| Tool | Does |
|---|---|
| Solvent | Removes the chemical, the others move left, a random one comes in at the end |
| Catalyst | Changes it and equal ones beside it: red, yellow, green, blue, pink, red |
| Stirrer | Swaps the two tanks beside it |
| Replicator | Copies it to the right, the others move on, the last one is lost |
| Centrifuge | Turns the tanks on both sides around it, as far as the shorter side goes |

When every tank has what it wants, the player gets a Synthetic Chemical and 30 experience, and the
tanks are empty. The wanted row is four random moves away from the first one, without the solvent. So it can
always be solved. At least four tanks differ.

## Storage and packets

- **Laboratory**: it is a switch like a gate. Tile, used piles and the result are one journal entry.
- **Tanks**: each keeps its two chemicals (`tank`), the processor nothing. A step changes the bag and
  up to ten tanks in one entry. A tank that was broken and built anew is empty, and the synthesis has
  to start again.
- **Clients** always read kind 53 behind a tank: the item in it and the item it wants, 4 bytes each,
  zero for nothing. Wureta did not know what they mean and showed text only. The Android client was read
  for it: it fills the tank with the first and draws the square with the second.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| No list of recipes | A book | Nobody can guess three kinds and their numbers |
| Clothes and synthoids from 200 of each chemical, some of which nobody finds | 5 synthetic ones and 40 others | A station gives one chemical in four hours |
| A new synthesis can differ in one tank | At least four | Or players would stop and start until it is a gift |
| Tanks are only lines in a dialog | Drawn by the client | See above |

## Not built yet

Recipes with things from events, guilds, ghosts and fishing, the Vehicle Replicator, the Barbecue Grill, and
the four chemicals of ghosts and radiation.
