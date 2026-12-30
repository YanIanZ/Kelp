# Forge

Part of feature W13, written on 2026-12-31. State: verified by programs, not seen in a stock
client. Needs the switch for blocks.

Some blocks hide something. Whoever breaks them finds materials, and makes blades and jewelry of
them on an anvil beside a hot forge.

1. Place an Anvil (3176, 150 gems) and a Forge (3194, 200 gems) right beside it, on its right.
2. Use Nuclear Fuel on the forge. Each adds 100 degrees, up to 1,500. Work needs 1,000.
3. Wear a Blacksmith's Apron (100 gems) and have Crystal Smithing Tools in the bag.
4. Use the wrench or a material on the anvil, and choose a work.

A work takes ten of its material, one set of tools and 100 degrees, and gives 40 experience. The
forge loses a degree in six seconds. Fuel costs 15 gems for five, tools cost 25.

| Work | Material | Hidden in | One of |
|---|---|---|---|
| Sword Blade | Tempered Steel Fragment | Steel Block | 5 |
| Warrior's Shield | Shield Fragment | Stone Wall | 10 |
| Pick Blade | Deep Iron Ingot | Rock | 20 |
| Shark-Tooth Necklace | Shark Tooth | Sand | 20 |
| Spiked Collar | Tempered Steel Spike | Death Spikes | 5 |
| Flaming Feathers | Embers | Lava Rock | 20 |
| Amber Necklace | Amber Resin | Amber Glass | 10 |
| Magic Infused Blade | Magic Ingot | Crystal Block | 5 |

Only a block that is lost can leave something. One that comes back leaves nothing more, or a single
block would be a mine without an end.

The necklaces and the collar can be worn. The others go into a [laboratory](CHEMISTRY.md):

| Result | Needs |
|---|---|
| Sword And Shield | 1 Warrior's Shield, 1 Sword Blade, 5 Golden Block |
| Twin Swords | 2 Sword Blade, 10 Golden Block, 5 Crystal Block |
| Climbing Picks | 2 Pick Blade, 10 Steel Block, 10 Wood Block |
| Danieldd's Chimera Wings | 2 Flaming Feathers, 10 Golden Block, 3 Synthetic Chemical |
| Sonic Buster Katana | 1 Magic Infused Blade, 10 Crystal Block, 10 High Tech Block |

## Storage and packets

The tile of the forge keeps its degrees and the time (`forge`), so it cools while the server is down.
The bag and the heat change in one journal entry.

Clients read kind 27 and 4 bytes behind a forge, and write that number over it as degrees. They
do not cool it by themselves, so the picture is as old as the last change. The page of the wrench is exact.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| 21 works, with materials from events and packs | 8, with materials from blocks | Nobody could get the others here |
| 100 of a material | 10 | It is a rare find |
| A design in the bag decides between two works | Buttons | The designs come from events |
| A Ring Of Smithing as well | Only the apron | The ring cannot be traded or sold |
| No page | A page with works, places to look and what is missing | - |

## Not built yet

13 works whose materials come from events, and the gearboxes, crests and plates that nothing uses yet.
