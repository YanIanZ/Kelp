# Weather machines

Part of feature W13, written on 2026-12-31. State: verified by programs, not seen in a stock client.

Every item with action 41 and collision 0 that players may have is one: 40 in the item file of
client 5.63. The number of its weather is in the item file too. The store sells each for 100 gems.

- **A punch** gives the world this weather, another one takes it away.
- **One at a time.** Turning one on stops the one before, in the same journal entry.
- **It rests for a second** after it was turned, so breaking it does not make the sky flicker.
- **Rights:** as for [switches](ACTING_BLOCKS.md), those who may break blocks and change objects.
- **Breaking** the machine that is on brings the ordinary weather back.
- **The wrench** shows whether it is on.

## Storage and packets

A machine is a switch in the data of its tile. The weather of a world is that of the machine that is
on, and it is stored nowhere else, so the two cannot differ. It is part of `.kwrld` files.

Clients hear `OnSetCurrentWeather` with the number once the change is stored. Whoever enters gets it
right behind the map, because a new map brings the ordinary weather.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Sends 80 when a machine is turned off, and 0 at the entrance | Always 0 | 80 is the weather of the Emerald City machine in this item file |
| Keeps the weather in the world and a mark in the machine | Only the mark | Nothing to repair when a machine disappears |

## Not built yet

Machines with settings: heatwave, background, stuff, epoch, and the one that changes by itself.
Staff cannot set the weather with a command.
