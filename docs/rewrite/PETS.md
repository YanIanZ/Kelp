# Battle pets

Feature W36, written on 2026-12-31. State: verified by programs, not seen in a stock client.
Needs the switch for blocks.

1. Place a Battle Pet Cage in a world that you own and use the wrench on it. Choose an item with a
   power, such as a leash, a dinosaur or a sprite. It becomes a pet and never comes out again.
2. Add two more powers of the same element. Each costs its item and 100 gems. With CRISPR Technology
   another element fits too.
3. Put the pet on your Battle Leash. Two pets fit on it. Wear the leash to show the first one.
4. `/pets` shows both, heals them and leads to the gyms. The wrench on a player who wears a leash, or
   `/petbattle NAME`, invites them to a duel.

| What | Gems |
|---|--:|
| Battle Pet Cage | 200 |
| Battle Leash | 300 |
| Pet Trainer Whistle | 100 |
| Second and third power | 100 each |
| Items with a power | By their rarity, or 60 to 175 for those without one |

## A fight

A fight goes in rounds of two seconds. Both sides choose, then swaps come first, then whatever protects
or helps, then the attacks. Against a player there are 30 seconds for a choice, and against the server
five minutes. Whoever misses three in a row gives up, and so does whoever leaves the world or takes off
the leash. After 60 rounds the side with more life left wins.

- A pet has 100 life. Air beats water, water beats fire, fire beats earth, earth beats air: 25% more
  damage, or 25% less.
- 172 items have a power, with the damage, the rest and the effect that the wiki has. Nine of them work
  by themselves, for example while the pet waits.
- A swap ends everything that is on a pet.
- Lost life stays after the fight. A bandage heals both pets. There are five, and one comes back every
  hour.

## Opponents

| Who | Prize |
|---|---|
| Pet Trainer, called with a whistle, stays for a day | A Pet Trainer Medal and 20 experience. The trainer leaves |
| Six gyms | A badge and 5 medals for the first win, 1 medal on a later day |
| Grand Tournament, for those with all badges | 25 medals for the first win, 5 on a later day |
| A player | Fame. The world hears of it |

A trainer sells fourteen things for medals, from five Whale Blocks for one to the Owls of Athena for 200.

## Rules

- A pet is three items in a container. It moves from the cage to the leash and back in one entry of the
  ledger, so it is never lost or doubled, also after a crash.
- Only the owner of a world and co-owners open a cage. A cage with a pet cannot be broken. The pet has to
  go to the leash or be set free first.
- What a pet lost stays with it in the cage.
- The medal of a trainer and the empty tile are one entry, so nobody gets it twice.
- Fights are in memory. They end without a result when the server stops.
- A test lets teams fight each opponent hundreds of times and checks that each can be won and lost.

## Packets

A cage is the tile extra 36: a name, and the three items. A trainer is 37: a name, a list of items and a
number. The pet on a leash is packet kind 33, with the player at 8 and the item at 52. The network helper
has to know it, so rebuild the transport after pulling this. Without these bytes clients would lose their
place in a world.

`KELP_QA_ALLOWANCE` gives new accounts 100 to 10,000 gems at their start, for tests.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| The fight runs on, and its page is drawn again every 0.6 seconds | Rounds, in which both sides choose | Buttons moved under the finger, and a slow connection lost |
| An item without a known power hits like a Puppy Leash | It makes no pet | Nobody should lose an item for nothing |
| Cage and leash are stored apart from each other | One entry | A crash could lose or double a pet |
| Powers cost 10 World Locks | 100 gems | Gems are the currency of Kelp |
| A cage with a pet can be broken, and the pet dies | It asks first | Too easy to do by mistake |
| Most items with a power come from old events | The store sells them | Nobody could make a team |
| Gym leaders give medals for every win | One prize a day | They would be a source without an end |

## Not built yet

Worlds for the gyms with their own trainers, trainers who come by themselves, seasons and tournaments of
players, spectators, the bar of the client for fights, whose packet nobody has recorded, and the Buckle
Design for the forge.
