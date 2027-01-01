# Weather machines

Part of feature W13, written on 2026-12-31. State: verified by programs, not seen in a stock client.

Every item with action 41 and collision 0 that players may have is one: 40 in the item file of
client 5.63. Five more have action 81. The number of its weather is in the item file too. The store sells each for 100 gems.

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

| Sends one byte for the five machines with action 81 and no settings | Type 40 with four bytes, which clients read for that action | The tiles behind them were read out of step |

## Machines with settings

The wrench opens them for those who may change objects. Settings take effect at once while the
machine is on. Item and wall are chosen with the picker of the client, and the player keeps them.

| Machine | Settings | Weather |
|---|---|---|
| Heatwave | Red, green, blue. One of them is 40 or more | 28 |
| Stuff | Any item that players can hold, gravity from -500 to 500, spin, inverted sky | 29 |
| Background | Any wall | 34 |
| Epoch | Ice age, volcano, floating islands, at least one, and minutes for each | 38, 39, 40 |
| Infinity | Minutes. It goes through the plain machines of the same world, from left to right | Theirs |

Those that change by themselves keep only when they were turned on. The weather follows from the
time since then, so a change is not stored, and a world that was asleep is where it should be.

Different from Wureta, on purpose: Infinity takes no machines out of the bag, so none can be lost
in it. Epoch without any age is refused instead of being an ice age.

The bytes of Epoch and Infinity are all zero. Nobody has explained what clients do with them.

## Not built yet

The guild machine, which needs guilds, and concert lights, whose bytes have another format.
Staff cannot set the weather with a command.
