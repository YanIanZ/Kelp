# Abilities of clothes

Part of feature W20, written on 2026-12-31. State: verified by programs, not seen in a stock
client. Needs the switch for blocks.

55 of the clothes that players can get do something while they are worn. The store and `/wardrobe` say
what, and `/find double jump` looks for it.

| Ability | Clothes, for example | What it does |
|---|---|---|
| Double jump | Fairy Wings, crystal wings, capes, Danieldd's Chimera Wings | Another jump in the air |
| High jump | Jetpack, Astronaut Pack, Soda Jetpack, Rocket Pack | Gravity 700 instead of 1,000 |
| Speedy | Air Robinsons, Riding Comet, silkworms to ride on | Speed 320 instead of 250 |
| Slow | Cursed Wizard Hat | Speed 150, whatever else is worn |
| Strong punch | Growsabers, Caveman Club, Twin Swords | Pushes others with 500 instead of 200 |
| Enhanced digging | Pickaxe, Explorer's Shovel, Rock Hammer | 9 damage instead of 6: two punches for dirt, not three |
| Long punch | Battle Trout | Two tiles further |
| Long but weak punch | Cyclopean Visor | One tile further, 4 damage, pulls others closer |
| Ninja stealth | Ninja Mask | A dark skin |

29 things also have a picture of their own for a punch. What is in the hand goes before face and back.

## Who decides

Clients jump, run and push by themselves with the numbers of one packet, kind 20: picture, reach,
abilities, force, speed and gravity. Everyone gets it again when somebody changes clothes. The server
decides what a punch reaches and how much damage it does. It allows 20 tiles a second, and
the fastest clothes need 10, so its check of movement stays as it was.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Anything on the back gives a double jump | Only wings and capes | A tea basket has no wings |
| Digging is a number that nothing reads | More damage | The item promises it |
| Abilities come from the text of a wiki | A table | A spelling decides nothing |

## Not built yet

Fireproof boots, luck and gifts, and everything whose clothes come from events. Colors of the skin and the hair.
