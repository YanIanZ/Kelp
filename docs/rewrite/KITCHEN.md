# Kitchen

Part of features W13 and W21, written on 2026-12-31. State: verified by programs, not seen in a
stock client. Needs the switch for blocks.

Animals, trees and the store give ingredients. An oven makes meals of them, and a meal helps with
trees and blocks for half an hour.

| | From |
|---|---|
| Milk, eggs, water, coffee, tea | [Providers](PROVIDERS.md) |
| Blueberry, apple, tomato, onion, lemon, cherry, water bucket, mud glob | Trees. Their seeds are mixed like others |
| Flour, spices, honey, bacon and 17 more | The store, five for 3 to 10 gems. `/find ingredient` lists them |
| Rice, swiss cheese, pumpkin | Blocks |

## Cooking

1. Use an ingredient on an oven and choose the heat. Medium and high heat make time run two and
   three times as fast.
2. Add the others in time. Spices and some ingredients can go in at any time.
3. Punch the oven at the right moment.

- **Points**: each ingredient that is within three seconds of its time, at low heat, has 100. Every
  second more costs four. The dish has the average, less 5 or 10 for every spoon too much or too
  few. It needs 60 points, or 50 in a Master Chef's Oven.
- **The cookbook** opens with the wrench, for everyone. It has 16 dishes with their times, and dough.
  While something cooks it says what to add next and when.
- **Dough** comes from flour and a water bucket within ten seconds.
- **Who**: whoever may build. An oven that is in use cannot be broken, a punch serves it.
- **What makes no dish** is lost.
- **Ovens**: Home Oven for 150 gems, Master Chef's Oven for 800.

## Meals

Use a meal anywhere to eat it. The same again starts its time anew, different ones add up. The own
card (`/profile`) shows what still lasts. A restart of the server ends it.

| For 30 minutes | Meals |
|---|---|
| Trees you plant grow 10% faster | Apple Strudel, Eggs Benedict, Deep-Fried Tropical Ice Cream. Tea for 5 minutes |
| A chance of 10% for one more gem from a block that is lost | Arroz Con Pollo, Fish Taco, Chips and Guacamole, Sweet Potato Tots |
| A chance of 25% for one more fruit from a ripe tree | Chocolate Bunny, Eggnog, Gingerbread Cookie, Pizza, Pumpkin Pie |
| Half as much experience again | Berry Crepes, Burger, Coconut Tart, Hot Chocolate. Coffee for 5 minutes |

Blocks that always come back give no more gems, or they could be broken for ever.

## Storage and packets

The tile keeps each ingredient with its time (`oven`). An ingredient is destroyed when it goes in, and
the dish is made when it comes out, each in one journal entry with the bag.

Clients get the flag 0x00010000, then kind 55, a number of 4 bytes, an empty list, a number of 4 and
one of 8 bytes, all zero. They read these bytes even without the flag. Kelp does not send what is
inside, because nobody has explained these numbers.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| "Ask your friends for recipes!" | A cookbook with times | Nobody can guess five ingredients to the second |
| Meals for surgery, pets and ghosts | For trees, blocks and experience | Those features do not exist here yet |
| Trees grow 5% faster | 10% | Half an hour of cooking should be felt |
| Meals change the look and speed of players | Only what the server decides | Clients move by themselves, which has to be tested with one |

Not built: 22 recipes with ingredients from events, fishing and old packs, sewing, forge, chemistry,
the replicator, and items that make a kitchen better.
