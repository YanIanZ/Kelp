# Effects on players

Part of feature W21, written on 2026-12-31. State: verified by programs, not seen in a stock
client. Needs the switch for blocks.

30 things are used on a player. Choose one and tap the place where somebody stands. `/find potion`
lists what the store sells, and `/profile` shows what still lasts.

| Way | Things | What it does |
|---|---|---|
| Color | Blueberry, Cherry, Avocado, Orange, Mint Julep, Spray Tan | Another skin for 30 minutes to an hour |
| Drawn by the client | Devil Horns, Devilfruit, Golden Halo, Perfume, Onion, Doppelganger Potion, Neon Gum, Habanero Pepper and Cheese Bread | Horns, a halo, a smell, a ghost, neon lines, fire |
| Luck | Lucky Clover, Rabbit's Foot | For 30 minutes every eighth block that is lost leaves another gem |
| Moving | Das Red Balloon, Bubble Gum | Up for two seconds |
| Thrown at somebody | Snowball, Egg, Tomato, Mud Glob, Water Balloon | Frozen for two seconds, dirty for up to a minute, or clean again |
| On somebody else | Valentine | A blush for an hour, and everyone in the world reads of it |
| Only for oneself | Spike Juice, Experience Potion, Flipping Coin | Five seconds without harm from spikes and lava, 10,000 experience, heads or tails |
| For all | Antidote, Fireworks | Ends every effect of somebody, or lights the sky |

## Rules

- An effect is an item and the time at which it ends. The same again starts anew. The newest color
  counts, everything else adds up.
- Effects stay when a player changes the world, and are forgotten when the server stops, like meals.
- Somebody who was frozen or lifted is left alone for ten seconds. Whoever ignores a player cannot
  be hit by them.
- What is thrown never hits oneself, apart from water.
- The server decides about luck, spikes and the coin. Clients float and stand still by themselves.
- Things that are ingredients or food for silkworms still go into an oven or to a worm first.

## Packets

Color: the skin in `OnSetClothing`. Pictures: bits of packet kind 20, for example 6 for horns, 11 for
ice, 15 for sparkles. An item that flies is packet kind 19, which the network helper has to know:
rebuild the transport after pulling this.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Duct Tape keeps somebody else from speaking for five minutes | Not there | Only staff may silence a player |
| Fire, Freeze, Curse and Ban Wands | Not there | They are tools of staff |
| Somebody can be frozen again and again | Ten seconds of rest | Nobody may be held |
| The Antidote cures whoever uses it | Whoever it is used on | The item says so |
| An effect that is there already takes the item and does nothing | It starts anew | Nothing is lost |

## Not built yet

The g-Virus with its infection, balloon fights, Megaphone and Party Screamer, pineapples, paper
crowns, and potions of guilds, fishing, surgery and pets, which wait for those features.
