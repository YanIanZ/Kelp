# Fishing

Feature W34, written on 2026-12-31. State: verified by programs, not seen in a stock client.
Needs the switch for blocks.

1. A Water Bucket on an empty tile fills it with water, for those who may change objects there. Once
   more takes the water out again, and that costs no bucket. A block takes its place.
2. Wear a Fishing Rod and use a bait on water one or two tiles beside you, level with you or below.
3. Sit still. Every second something bites with a chance of 30%. The water splashes, and a punch
   within 2.5 seconds reels it in. A punch at any other time finds nothing, and the bait is lost.
4. `/fish` pays for all fish by their weight.

| Rod or hat | Gems | What it does |
|---|--:|---|
| Fishing Rod | By its rarity | |
| Licorice Rod | 400 | Bites in half of the seconds |
| E-Z Rod | 600 | Five seconds to reel in |
| Goldenrod | 1,200 | Fish are a quarter heavier |
| Fishing Hat | 150 | One bait of twenty is not used up |

**Baits:** Wiggly Worms cost 5 gems for 5. They bring Shiny Flashy Things, those Salmon Eggs, then
Fishing Flies, Shrimp Lures and Whizmo Gizmos, each with better fish. Five more kinds are in the store
for the fish of Halloween, Winterfest, summer and the deep sea.

**Catches:** 37 kinds of fish, whose number in the bag is their weight in pounds, and 21 things that
nobody sells, such as a Tentacle Beard or Davy Jones' Chest. A gem is paid for 15 pounds, for 12 of the
ghostly ones and for 6 of whales, sharks and other rare ones.

## Rules

- The server decides what bites when it splashes, not when it is reeled in.
- Anyone may fish in the water of others.
- A line is lost when the player moves, changes the rod, leaves or does anything else with the hand.
- A fish that does not fit into the bag gets away. Up to 200 pounds of a kind fit.
- A test makes sure that no bait of the store pays more than it costs, apart from the worm, which takes time.

## Packets

A line is packet kind 31: byte 7 is 0 to cast and 2 to reel in, then the player at 8 and the tile at 48
and 52. The network helper has to know it, so rebuild the transport after pulling this. Water is
bit 14 of a tile and `0x04000000` for clients.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| A fish falls to the ground if there is one of its kind already | Pounds of a kind add up | They are paid by the pound |
| Fish are sold for locks, by steps of weight | Gems, by the pound | Gems are the currency of Kelp |
| `/statsfish` makes bites come sooner, for locks | Better rods | The same without another shop |
| A catch gives up to 999 experience | 1 to 11 for a fish, 5 for anything else | It was the rarity of the bait |
| Only tiles diagonally below | Beside as well | A lake at the same height |

## Not built yet

Fish tanks and training, lobster traps, wall mounts, and quests and contests for fish.
