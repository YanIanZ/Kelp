# Manual client checklist

Status of every item: **PENDING_MANUAL_QA**, scheduled for 0.9.1. Automated tests cover the same flows
with a scripted client, which cannot judge what a stock client draws. Write the
result, date and client version next to each item. The order is in the
[qualification package](QUALIFICATION_0_9_1.md).

## Setup

1. The login host must resolve to this machine. `/etc/hosts` needs
   `127.0.0.1` entries for `www.growtopia1.com`, `growtopia1.com`,
   `www.growtopia2.com` and `growtopia2.com`. Remove them after testing.
2. Start Nemo and then Kelp as described in [LISTENER.md](../LISTENER.md). Storage,
   terrain and dialogs need no switch.
3. Use a disposable account. It starts with 100 gems, whatever it had before.

## A. Dialog studio

| # | Do | Expect | Result |
|---|---|---|---|
| A1 | Type `/dialogs` | Six text fields, Preview, Preview defaults, Cancel. | |
| A2 | Change title, message and colors, press Preview | Your colors on background, border, title and text | |
| A3 | Enter `nothex` as background, press Preview | Editor stays open with a red message and keeps your other text | |
| A4 | Enter a title with more than 28 characters, if the client allows it | Red message at the title | |
| A5 | Press Save style, then type `/panel` | "Style saved." and a panel in your style | |
| A6 | Save twice within three seconds | Preview stays open and asks you to wait | |
| A7 | Try text codes `0 1 3 5 7 8 o p` | Each gives a distinct color. Note the color, Kelp's previews approximate it | |
| A8 | Press Cancel or Esc in each dialog | It closes and movement works | |

## B. Terrain

| # | Do | Expect | Result |
|---|---|---|---|
| B1 | Enter a new world name | Rolling ground, caves, EXIT door on bedrock near the center | |
| B2 | Look at your feet at the entrance and on slopes | Standing on the ground, not in or above it | |
| B3 | Walk to both edges | No missing or wrong tiles, no rubber-banding | |
| B4 | Step onto lava | Respawn at the entrance or checkpoint | |
| B5 | Dig next to the door, then the block below it | Next to it works, below it is protected | |
| B6 | Judge the landscape | Acceptable as the default for new worlds? | |

## C. Storage and Kelp Supply

| # | Do | Expect | Result |
|---|---|---|---|
| C1 | Open the store on first login | 100 gems | |
| C2 | Buy Rock | 85 gems, 5 Rock in the backpack, shown at once | |
| C3 | Double-click a purchase quickly | One purchase | |
| C4 | Buy the daily deal, reopen the store | The deal is gone until 00:00 WIB | |
| C5 | Spend until a pack is too expensive, then try it | "Not enough gems." Nothing changes | |
| C6 | Fill the backpack with 200 Dirt, buy a bundle | "Not enough backpack space." Nothing changes | |
| C7 | Dig a visible pattern, place blocks, leave and return | Pattern is still there | |
| C8 | Restart Kelp with SIGINT, log in again | Pattern, bag, gems, `/receipts` and green own world are the same | |
| C9 | Dig, then stop Kelp with SIGKILL within five seconds, restart | As C8, including the last block | |
| C10 | Second account enters your world | Sees your edits. The world stays yours | |

After C, audit the log. It must say `reconciled`:

```sh
cargo run --locked -- dev ledger-inspect --in "$KELP_QA_ROOT/database/kelp.redb"
```

## D. Login

| # | Do | Expect | Result |
|---|---|---|---|
| D1 | Quit the client, start it again, use the remembered login | World menu without typing the password | |

D1 needs the separate combined build with native resume. Its scripted test does not
match the current QA client, so this path has no automated coverage.

## E. Not in the running build

These exist only as library code in `feature/toolkit-next`. There is nothing to
check on a client until the listener uses them. Listed so that they are not
forgotten:

| # | Feature | What a client must confirm |
|---|---|---|
| E1 | Dungeons, sky islands, strata | Real item IDs for walls and layers, ledges climbable with the client's own jump height |
| E2 | Items on the ground | Packets for drops and pickup, position within a tile |
| E3 | Shops and auctions | Dialogs readable, prices shown before buying |
| E4 | Chat channels | Prefixes and colors, private messages |
| E5 | Health | Whether the client can show it at all |
| E6 | Toggles, choices, multiple choices | Native dialog commands, see `native_issues` |

## F. Build of `feature/toolkit-next` with all flags

Not the running build. Needs a separate start with a copy of the data, see
[flags](../reports/INTEGRATION_STATUS.md#flags). Everything here is UNVERIFIED on a
stock client. The scripted client has confirmed what the server does, not what it
looks like.

| # | Do | Expect | Result |
|---|---|---|---|
| F1 | As a visitor dig and place in someone's world | A line says you may not. The block does not vanish or appear, also after re-entering | |
| F2 | Owner: `/world role NAME builder`, then `/world remove NAME` | The other player can build, then cannot, without re-entering | |
| F3 | `/help`, `/help world`, `/world info`, `/world log` | Panels readable, lines not cut off | |
| F4 | Speak, `/all`, `/msg` | Lines readable and in the right place. Is a speech bubble missing? | |
| F5 | Auction, offer and trade with two accounts | Bag and gems change at once for both, also for the one who did nothing | |
| F6 | `/fill dirt` as operator | All blocks appear at once for everyone | |
| F7 | New world with `KELP_QA_TERRAIN=features` | You arrive at the door. Islands and dungeons can be climbed | |
| F8 | Fill the bag, then win an auction | The rest arrives after `/claim` | |
| F9 | Drop dirt, step away, step back | The pile lies in front of you with its count, then goes into the bag | |
| F10 | Break some blocks with a second player watching | Most are gone. Some leave a seed or gems, and both see them at the block. When one takes them they vanish for both | |
| F11 | Leave a pile, leave the world, enter again | The pile is there once and can be picked up | |
| F14 | Place a sign, use the wrench on it, write something with a color | The text shows when you stand in front of it, also for others and after entering again | |
| F20 | Place a mailbox and a bulletin board. Let another player use the wrench on both and write something, then look yourself | The mailbox shows that it has letters, and only you can read them. The post is on the board for everyone, and the picture beside it removes it | |
| F21 | Place a Dice Block and a Roshambo Block. Punch both slowly, let another player do the same, use the wrench, and hold a contest | The dice rolls and stops at the number in the chat, for both players. The hand in the chat is the one on the block. Slow punches never break it | |
| F22 | Use items on a Display Block and a Display Shelf, also something to wear. Let another player use an item on your Donation Box and write a note | Both players see the items in the blocks. The box shows that it has a gift, and only you can read the note and take it out | |
| F23 | Use a hat and a shirt on a Mannequin, write on its sign with the wrench, then press "Swap with what I wear". Punch it once | Both players see the clothes on the mannequin and its sign. After the swap you wear its clothes and it wears yours. The punch takes one thing off | |
| F24 | Place a Vending Machine, use dirt on it, set 2 for 5 gems and let another player buy. Then upgrade it and search with `/shops dirt` from another world | Both players see the item in the machine. Note what the client writes beside the price. The gems arrive at once, and the search leads to the machine | |
| F25 | Place a Storage Box, use several items on it, look for one with the wrench, then upgrade the box. Make another player co-owner and let them take something | The picture of the box changes for both players at the upgrade, and everything is still inside. The page names who took what. The box looks right after entering again | |
| F26 | Place a Chicken and a Science Station, enter the world again, and come back after six hours | Both are drawn growing, and the world looks right around them. One punch gives eggs or a chemical, and the block stays | |
| F27 | Place a Home Oven, enter the world again, follow a recipe of its cookbook at low heat, and eat the dish | The world looks right around the oven. The punch at the time of the book gives the dish, and `/profile` shows what the meal does | |
| F28 | Set a password on a Password Door and three ways on a Gateway To Adventure. Let another player walk into both | The question opens, the player can move at once, and the right password or a button leads on | |
| F29 | Place two weather machines, for example Night and Snowy (`/find weather`). Punch one, then the other, then the second again. Let another player enter in between | The sky changes for both players at once, the visitor sees the same one, and the last punch brings back the ordinary sky | |
| F30 | Buy the machines Stuff, Heatwave and Background. Turn each on, then use the wrench on it and change its settings. For Stuff and Background choose an item with the picker | The picker shows the bag and closes the page. The chosen item falls, the sky takes the color or the wall, at once and for every player |  |
| F31 | Place a Small Lock. Let another player build next to it, then add them with the wrench and try again. Let one of you enter anew. Then break the lock | The client draws the locked tiles. Only you and players on the list can build there. After breaking nothing is locked, and the lock is in your bag |  |
| F32 | Place a Sewing Machine, follow a pattern of its book with stitches of your level, enter the world again between two pieces, and wear the result | The machine shows the bolts, also after entering. The clothes are drawn |  |
| F33 | Place a Laboratory beside the entrance. Punch it, drop 10 Candy Cane, 10 Chocolate Swirl and 25 Sugar Cane into it, punch it again | It opens and closes. The ingredients vanish and a sprinkles block lies there, which you can pick up |  |
| F34 | Place a Chemsynth Processor with ten tanks to its right. Have 5 of each chemical, start it with the wrench, and use a tool on a tank. Let another player enter | Each tank is filled with its color, and its small square has the wanted one. Both players see every change |  |
| F35 | Place an Anvil with a Forge on its right. Use Nuclear Fuel on the forge eleven times, then the wrench on both | The client writes the degrees over the forge. The page of the anvil lists the works and what you have |  |
| F36 | Place a Silkworm. Use food, a Water Bucket and a toy on it, then the wrench. Start a server with `KELP_QA_WORM_DAY=30` to see it grow | The client draws a grey worm that dances for the toy, changes its color with food and grows. The page shows times and food. A leash on a grown one leaves a worm to wear |  |
| F37 | Wear Fairy Wings, a Jetpack, Air Robinsons, a Pickaxe and a Battle Trout, one after another | Jump twice, jump higher, run faster, break dirt with two punches, and punch two tiles further with a picture of its own. All of it ends when they come off |  |
| F38 | Buy Spray Tan, Lucky Clover, Devil Horns, Das Red Balloon and Snowball (`/find potion`). Use the first four on yourself and throw the last at another player. Then use an Antidote | The skin turns brown, sparkles and horns appear, you float for two seconds, and the other one is blue and cannot move for two seconds. The Antidote ends all of it. Both players see the same |  |
| F39 | Buy a Paintbrush, red paint, Block Glue, an Enchanted Spatula, a Pocket Lighter and Grow Spray (`/find tool`). Wear the brush, use the paint and the lighter on a block, glue on another, the spatula on something that has two sides. Put the fire out with a Water Bucket and spray a tree | The block is red and burns, also for others and after entering again. The glued one joins its neighbors, the other one turns around, the water ends the fire, the tree grows |  |
| F40 | Choose another skin in the options. Place a Bathtub, stand in front of it and use a hair dye four times, then Shampoo. Do the same with Eye Drops in front of a Bathroom Mirror | The skin changes at once. The hair takes on the color step by step and you are seen showering. The eyes change as well. All of it is there after entering again and for others |  |
| F41 | Use a Water Bucket on an empty tile beside you, wear a Fishing Rod and use a Wiggly Worm on the water. Punch when it splashes, then open `/fish` | The tile shows water and the line hangs in it, for others as well. After the splash a punch brings a fish that flies to you. Moving pulls the line out. The market pays by weight |  |
| F42 | In a world you own place a Battle Pet Cage, use the wrench on it and add three items with a power. Put the pet on a Battle Leash, wear it, use a Pet Trainer Whistle and fight. Then `/petbattle` with a second player | The cage draws the pet inside, the trainer stands there, and the pet follows whoever wears the leash, for others as well. A swap changes the pet. Pages of the fight follow each choice, and in a duel they open for both. The trainer leaves after a defeat |  |
| F43 | With sound on, open `/missions` and finish First Furrow: break three blocks, plant a seed, harvest the tree. Take the reward. Start a server with `KELP_QA_QUICK_MISSIONS=1` for Garden Keeper, then wear its title. Let a second player watch, and a third one enter later | The counts rise. The reward brings gems and one sound that only you hear. The words stand after your name for both others. Entering again plays nothing |  |
| F44 | Type `/mail`. Write to a player who is away, then send dirt to a friend with `/mail pack NAME`. Let the friend log in, read and take it | The friend reads how many letters are new. The pages fit the screen, the text field takes 200 characters, and the dirt is in the bag once |  |
| F43a | Finish First Furrow and take its reward, then start A Builder's Start in `/missions`. Place and break blocks, and try to start the other one | The next goal is named, counts move in the middle of the screen, and the other start says that you chose already | |
| F45 | With `/mail pack NAME`, press "Send only gems" and send gems to a friend. Then send gems with the goods on one page, and watch your purse | The purse of the sender goes down once, the purse of the receiver goes up once, the letter lists the gems, and a second send of the same page pays nothing |  |
| F67 | As in F31, but type 1 into "Hours for new people" before you press Add. Look at the page again | The number field takes a number, and the page says "up to an hour left" | |
| F46 | An operator types `/sanction mute NAME 1h testing`. The other player opens `/restrictions` and appeals. The operator opens Reports | Both see readable pages, and both hear of the decision | |
| F47 | Type `/favorite add` in a world, leave to the menu of worlds and open its categories. Then keep an outfit in the wardrobe, take everything off and wear it | The world is first in the menu and under Favorites. All clothes are back at once | |
| F48 | Type `/guild`, create a guild, invite another player, accept, promote/demote, send `/guild chat`, transfer leadership, and leave | Pages fit the screen, guild chat reaches members with `[guild]`, leadership transfer and succession keep one valid leader | |
| F49 | Open Guild Vault from `/guild` (or `/guild vault`), deposit dirt (or a two-word item via the backpack picker) as a member, verify withdrawal is refused under Officer policy, promote to officer and withdraw via the vault picker, demote and verify refusal, change policy as leader, and open Vault receipts (`/guild vault log`) | Vault lists deposited stacks, pickers submit without typing item names, policy changes take effect immediately, and receipt log shows each deposit and withdrawal newest-first with actor and receipt number | |
| F50 | Open Contributions from `/guild` (or `/guild contribute`), contribute items via command or the backpack picker, cross a milestone (100 pts), verify top contributors list, then leave the guild, join another guild, and try to contribute again | Item contributions deduct from backpack and add 10 pts per common item once stored, milestone banner updates, and switching guilds during the same cycle refuses further contributions until the next cycle | |
| F51 | Open Leaderboard from Contributions, let an operator type `/guild settle`, then press the claim button as a member with enough points | The own guild is marked, the number of gems at the top rises once, and a second try says it was claimed | |
| F70 | Plant a seed, mix another seed onto the unripe tree, use the wrench on it, then type `/diary` and search a two-word name such as `Cave Background` | Invalid pairs keep the seed. A new mix announces the discovery once, the inspector names both parents, and Seed Diary lists and filters it without duplicates | |
| F71 | Buy Steam Stomper, Steam Tubes, Steam Lamp and Steam Door in `/find`. Lead tubes from below the stomper to below the lamp and jump on the stomper. Then put the door there. Also turn a Steam Crank and walk into Steam Spikes that are up | The lamp lights for ten seconds, the door opens and closes, the crank and the spikes look as they are. Note whether steam is seen moving and whether spikes stop players or not | |
| F52 | As an operator type `/event plan rain-watch 1 5`, then open `/events` and the event | It rains in every world at once, counts rise with broken blocks, and with `/event cancel` the weather of a machine comes back | |
| F53 | Enter a world with a new account while another player is there, then break three blocks. Let the other one leave and come back | A line in the middle names the first goal and counts along. Both read who enters and leaves, with a bubble and the sound of a door. Nothing says Kelp menu | |
| F54 | With sound on, place and break dirt, wood, rock and glass, plant a seed and harvest a ripe tree. Punch bedrock, the white door and the air. Let a second player watch | Each has its own sound and animation, for both players. Bedrock and the door answer "It's too strong to break.", the air is silent. Nothing is drawn twice | |
| F55 | Plant a Dirt Seed and use another Dirt Seed on it, then a third one. Let a second player watch | The splice names both seeds and the new tree above your head, with a sound. The third is refused above your head. The second player sees only the tree | |
| F56 | Sell something in a Vending Machine to a second player in the same world | Both hear a till once and read what was sold | |
| F15 | Place two doors, give one the ID `UP` and let the other lead to `:UP`. Go through it | You come out of the second door and can move at once, the picture zooms out, others see it | |
| F16 | Let a door lead to another world of yours with `WORLD:ID`, then lock it with the checkbox | You arrive at the door or marker with that ID. A visitor reads that the door is locked and can move on | |
| F17 | Place a torch and a dragon gate, punch each once | The torch changes for everyone. You can walk through the gate until you punch it again | |
| F18 | Touch a checkpoint, then walk into death spikes from the side and from above | You come back to the checkpoint both times and can move at once | |
| F19 | Jump on a mushroom and slide over ice | It feels as usual, and you are not put back | |
| F13 | Harvest a tree with some rarity | Coins in several colors lie there. Touching them raises the number at the top by exactly their value, also after opening the store | |
| F12 | Trash dirt | A question with the amount, then a line. Fist and wrench are refused | |
| F57 | Type `/sb hello there` and press Send while a second player is online, then once more and `/announce-cancel` at once | The page names the price and the readers. After ten seconds both read the line, with your world. The one taken back is never shown, and its 25 gems are back | |
| F58 | Place and break 50 blocks, then open Achievements in `/profile` and Your collection | Bricklayer and Rubble Maker appear in the middle of the screen with a sound, and 5 gems each. The page shows the next steps, the collection the names of all you had | |
| F59 | Open the store and go through all five tabs | Each tab has its own picture, each pack too, none is blank or the wrong one. Too few gems: a line says how many are missing | |
| F60 | Open Seed Diary in the profile | The book of the client opens, not a dialog. Dirt and what you planted or mixed is marked | |
| F61 | Press the button for friends of the client | Social Portal, then Show Friends. The profile has no Friends button | |
| F62 | Open the profile, a sign and the trade question | The usual panel of the client, no green one. Buttons below each other | |
| F63 | Wrench a sign, a door, a small lock and your vending machine. Change something and press OK, then again and press Cancel | OK saves, Cancel changes nothing. Buying asks once more with You'll give and You'll get | |
| F64 | Choose dirt in the bag and press Info. Then the same with a seed, a lock and clothes | About Dirt with its description and one OK button. A seed names its tree and rarity | |
| F65 | Drop 2 dirt, then trash 1, then trash again and leave the number at 0 | How many to drop?, with a warning about trades. Trash begins at 0, and 0 destroys nothing | |
| F66 | Let a friend put two gifts into your donation box, check one of them and press Retrieve Selected Gifts. Dress a mannequin, write on it and press OK | Only the checked gift arrives. The mannequin has its sign, and its clothes stay on | |

## Checks without a stock client

`tools/qa_client.py` runs a scripted client against explicit local addresses. See
[LISTENER.md](../LISTENER.md#isolated-client). It does not replace A to D.

| F68 | With `KELP_QA_ALLOWANCE=1000` and the store's soil, plant and harvest 10 trees so Green Fingers is earned. Type `/title` and press Green Fingers. Let a second player watch, and a third one enter later | The grey line says what the achievement takes. The words stand after the name for both others, once, and again for a visitor who enters late |  |
| F69 | Start with an item file from `tools/stock_items.py`, log in and open the store | No "A download failed". Things of private servers look like another item | |
| F70 | Open Seed Diary twice, plant something new and open it again | The book does not blink. The new plant is in it | |
| F71 | Put a block above the white door, leave and enter again, also while a friend stands in the door | The block can be placed. Both come out of the door | |
| F72 | Press the button for friends of the client and compare with the original game | Social Portal with Show Friends, Community Hub, Show Apprentices, Create Guild or Show Guild Members, Trade History and Back. The hub and the apprentices say that they are not here yet | |
