# Changelog

Kelp follows [semantic versioning](https://semver.org). Nothing has been released yet.

## Unreleased

### Added

- World Locks and Diamond Locks, which players own, trade and drop. The store sells World Locks for
  2,000 gems, and `/find world lock` as well. A tap on oneself changes a hundred of them into a Diamond Lock, or back.
- Vending machines sell for World Locks, per item or per lock, and keep them until the owner collects
  them. Machines that sold for gems need a new price.
- The menu of worlds has the parts of the original: Top Worlds, My Worlds and Recently Visited
  Worlds, and a page of random ones. The console asks where to go and tells how many are online.
- The store is that of the original game: its tabs, pictures, packs and gem prices. Clothes that
  only the store has can be bought there. Receipts and refusals read as players know them.
- Seed Diary opens the book that clients have themselves, filled with what the player had,
  planted and mixed.
- The button for friends of the client opens the Social Portal, with friends who are online,
  all friends, guild and mail. The profile has no button for friends any more.
- Dialogs have the panel of the client instead of green ones. Signs, doors, locks and vending
  machines are saved with the OK button that clients draw beside Cancel, and the menu of another
  player has the buttons and the order of the original game.
- Info in the bag shows what the item file says about an item, its rarity and how its seed is
  made. Dropping, trashing and trading ask how many in the words of the original game. Trash
  begins at zero, and zero destroys nothing.
- The Social Portal has the buttons of the original game. Trade History lists the last 20 trades.
  Community Hub and Show Apprentices are not here yet and say so. Mail is reached with `/mail`.
- `tools/stock_items.py` writes an item file that asks clients only for files they have, so that
  they no longer say "A download failed".
- Gifts in a box and clothes on a mannequin are taken back with checks, as in the original game.
- New worlds are a cove where the item file knows its blocks: a level island with the entrance,
  a beach and water on both sides, and caves with a hall, a garden of seaweed and a wreck.
  Pools of lava and loose lava wait for those who dig deeper. What stands there leaves nothing when it is broken, and the chest is always empty. Worlds that
  exist already stay as they are.
- Four titles from achievements: `/title green` (Green Fingers), `/title planner` (Town Planner),
  `/title salt` (Old Salt) and `/title curator` (Curator). `/title` shows the missing ones in
  grey with what the achievement takes, and a title leaves a name as soon as it is not earned.
- Whoever enters a world reads how many are there, which events run and what to do next. The
  others see and hear who enters and leaves.
- Clients animate and play what happens to tiles: placing, planting, breaking and harvesting. They
  heard only of the new state before, which is silent. Rebuild the helper.
- A punch at a block that never breaks says so above the player, with a sound. A punch into the
  air is no longer answered.
- Trees of farmable blocks, such as Dirt, Laser Grid and Chandelier, carry 4 to 11 blocks.
  Others still carry 1 to 5.
- A splice shows above the player what will grow, with a sound, and so does a refusal.
- Buyer and seller hear a sale in a vending machine.
- `/achievements`, also in `/profile`: 19 steps in breaking, placing, harvesting, mixing, fishing,
  selling and collecting, each with gems once. `/collection` shows every kind of thing you ever had.
- Missions count along in the middle of the screen while you play.
- After First Furrow a player chooses one of two ways to go on, A Gardener's Start or A Builder's
  Start. Missions can count placed blocks.
- Gems go with a letter, or on their own with `/mail gems NAME AMOUNT TEXT`. Those that wait with
  goods are a balance of their own, so they outlast a crash and old receipts.
- The observe guard is connected to the listener: denied edits, unreached tile actions and
  forged dialog answers are recorded per account. The last two count, and a score above 60 writes one
  `qa watch` line to stderr per account per ten minutes. Nothing is refused or kicked.
- `tools/load_qa.py` runs 10, 25, 50 and 100 players for a minute each and prints login
  time, tick p50/p95/p99 and moves per second; `--listener` adds a real listener row per
  tier up to 64 players, with the server's own tick percentiles. The numbers and their
  gaps are in [docs/rewrite/LOAD.md](docs/rewrite/LOAD.md).
- Gems, bags and worlds are in an embedded database, `database/kelp.redb`.
- Accounts, checkpoints, dialog styles and kept browser logins are in the same database.
- `dev ledger-migrate` moves the ledger and the accounts of an earlier build. It compares both
  first and leaves the old files as they were.
- Steam: stompers and revolvers let it out, tubes, valves, collectors and others lead it, and it
  moves doors and spikes and lights lamps.
- `/diary` (and Seed Diary in `/profile`) keeps each splice recipe a player has
  discovered by mixing two seeds, with multi-word search and provenance in the block inspector.
- `/announce TEXT` or `/sb TEXT` says something to everyone online for 25 gems. A page shows the
  price and how many would read it, and it can be taken back for ten seconds.
- `/redeem` for codes that an operator gives away, one payment for each, and an address of the
  community, which players read when they enter a world.
- Favorite worlds, first in the menu of worlds and with `/favorites`, and outfits that are put on
  with one button or `/outfit wear`.
- `/restrictions` shows what an operator has forbidden you, and `/appeal` asks for another look,
  once for each. Operators find appeals under Reports.
- A flood of password checks does not hold up players who bring a token from an earlier login.
- Access to the area of a lock can end by itself, after 1 to 720 hours.
- Backups while the server runs, with `KELP_BACKUP_DIR`, and `dev backup` and `dev restore`. A
  restored server has the same goods, worlds and rights, and nobody is logged in.
- Items on the ground: drop, trash and pick up. They survive a crash.
- Auctions and offers for everything that can change hands. The menu lists the backpack.
- Online status, two titles for high levels and a notebook, from the player menu or with
  `/status`, `/title` and `/notes`.
- Signs. The wrench asks what to write, for those who may change objects.
- Bulletin boards, on which everyone can post, and mailboxes, whose letters only the owner reads.
- Doors and portals lead to another world, or to a door or path marker with an ID. They can be
  locked for visitors. Dialogs of the client can have checkboxes.
- 96 more blocks: hazards, checkpoints, switches, gates, and blocks that bounce, slide or make
  sounds. A punch turns a switch or opens a gate, for those who may build.
- Dice, and a block for rock, paper, scissors. Everyone can throw, the wrench shows the last ten
  throws, and the owner of a world can hold a contest.
- Display blocks and shelves show items of the owner. Everyone can leave gifts with a note in
  donation boxes. Blocks with something in them cannot be broken.
- Mannequins wear clothes and have a sign. One button swaps clothes with them.
- Vending machines sell goods for gems while their owner is away. `/shops` finds DigiVends in all
  worlds.
- Storage boxes, the Safe Vault and the Dynasty Vase keep goods. Levels can be upgraded with
  everything inside, and one button puts away all that is there already.
- Cows, chickens, wells and five more blocks give milk, eggs and other goods every few hours.
- Ovens and a cookbook with 16 dishes. Meals help with trees, gems and experience for half an hour.
  Eight fruits grow on trees, and the store sells ingredients.
- Password doors, and gateways that let players choose one of five ways.
- 45 weather machines. A punch changes the sky for everyone in the world. Five more have
  settings: a color, falling items, a wall as the sky, or weather that changes by itself.
- Sewing machines with a pattern book: 105 patterns for clothes, bunting and awnings.
- Laboratories that mix what is dropped into them, with a book of recipes, and Chemsynth: a
  puzzle of ten tanks and five tools.
- Rare finds in eight kinds of blocks, and a forge with an anvil that makes blades and jewelry of them.
- Abilities of 55 clothes: double and high jumps, speed, strong and long punches, faster digging.
- 30 things to use on players: colors, horns, luck, balloons, snowballs, valentines and an antidote.
- Paint in seven colors, glue, a spatula that turns blocks, fire and water, and sprays that make trees
  older. Blocks with two sides look where the player looks.
- Eight skins to choose in the options, and dyes for hair, eyes and pupils.
- Battle pets: cages, a leash for two, 172 powers, trainers, six gyms, a tournament and duels. `/pets` and `/petbattle`.
- Letters to players, also while they are away, with goods for friends. `/mail`.
- Guild membership, ranks, expiring invitations, leadership transfer, guild chat, directory
  pages, a ledger-backed guild vault with configurable withdrawal rank, backpack/vault pickers,
  and receipt log, plus cycle-based guild contributions (item donations and gameplay deeds),
  milestones, and guild-switch freeze in `/guild`, `/guild vault`, and `/guild contribute`.
- Guild cycles with a leaderboard, ended by an operator, and gems for the best guilds.
  `/guild leaderboard`, `/guild settle` and `/guild claim`.
- A calendar of events with goals, weather, more experience and rewards, in packs with versions.
  `/events` and `/event`.
- Missions with rewards in `/missions`, and the title Garden Keeper for one of them.
- Fishing: water in tiles, four rods, eleven baits, 37 kinds of fish, and `/fish` to sell them.
- Silkworms that live on food and water, give thread of nine colors, and can be worn on a leash.
- Small, Big, Huge and Builder's Locks protect a part of a world, with a list of players.
- Gems in ripe trees, up to a quarter of the rarity of the block. Touching them pays them out.
- `.kwrld` files for worlds, with `dev world-export`, `world-import` and `world-format`.

### Changed

- Test credits are called gems. Balances and prices stay. `/receipts` no longer shows what was
  left after each purchase. An older build cannot open a database with gems on the ground.
- What blocks and trees leave lies on the ground instead of going into the bag, so a full
  bag no longer stops the last punch.
- With an item file, a broken block is lost. It leaves a seed, gems, or seldom itself, by the
  chances of Wureta. Blocks cost more in the store, at least what their gems are worth.
- Comfort 1.8 at 511cea4, which is not published yet. Databases stay as they are.
- The server waits until its database is closed before it ends.

### Fixed

- `dev backup`, `dev restore` and `dev ledger-inspect` read `KELP_QA_ITEMS`. Before, they refused every
  database in which somebody owns something from the item file.
- Clients that fetch a new item file and then say nothing no longer stay at "Logging on". They get
  the menu after five seconds.
- The tile above the white door can be built on. Everybody comes out of the door, also when others
  stand in it or a block is above it, and a checkpoint can be shared.
- The seed diary of the client is filled before it is opened and only when something is new, so it
  no longer blinks.
- `tools/qa_client.py up` ends when one of its servers does, instead of looking alive.
- The server goes on when its network helper stands still for up to 20 seconds, for example on a
  machine that is far too busy. Before, 4 seconds ended the game for everybody.
- Whoever pays an old price in a vending machine now sees the new offer at once.
- In the library, planting and harvesting were two commits each. A crash between them lost the
  seed or the fruit. The server was not affected. Both are one commit now, and a harvest draws
  the same again when it is repeated.
- A player is no longer reported as unknown when the account could not be read.
- A wall that is put behind a tree no longer resets the tree on the screen.
- Clothes come off for everyone when they leave the bag, also after a sale or a drop.
- The reach and the rate of a tool packet are proven from the outside: a tile ten tiles away is
  refused, a second edit on one step is dropped, and a step further than one tile is answered with
  the true place. See [docs/rewrite/ANTICHEAT.md](docs/rewrite/ANTICHEAT.md).

### Removed

- The Kelp menu, `/menu`, and its buttons. Its pages have their own commands, see `/help`.
- PostgreSQL, the feature `postgres` and `KELP_PG_SOCKET`. The start stops if it is set.
- The file log as a store. It is only read to move it.

### Upgrading

- Rebuild the network helper together with the server. An older one stops at the new packets.
- Stop the server, back up the account directory and run `dev ledger-migrate --root DIR`,
  then again with `--apply`. Earlier builds refuse to start afterwards.

## 0.9.0-beta (2026-12-30, not published)

The foundation of versions 0.1 to 0.8, which were not released separately. The
[development log](#development-log) below has every step.

### Added

- Accounts with single-use tickets, sessions, account-wide logout and bans.
- Generated worlds with owners, roles, rights and an audit log.
- One ledger for credits, bags and worlds, in files or PostgreSQL.
- Kelp Supply, a store for test credits with daily deals and receipts.
- Connections from other machines through WireGuard on Linux.
- Gameplay toolkit with procedural generation, dialogs, commands and an economy.
- Tests with real UDP clients, lost packets, killed processes, and unit tests in which
  storage fails at every write.

### Changed

- Storage, terrain, dialogs and world rights have one implementation without switches.
- Changes are written beside the simulation, and players see them once they are stored.
- The network helper must be confined, on Linux and macOS.
- Comfort is pinned at 1c00bbb.
- CI also covers PostgreSQL, macOS, the oldest supported compiler, dependencies, secrets and
  documents.
- The version is 0.9.0-beta instead of 0.1.0-dev. Behavior and stored data are unchanged.
- Reorganized the README, roadmap, changelog, architecture and testing guide.

### Upgrading

- Build the server and the network helper from the same revision.
- Back up the whole account directory, or run `pg_dump`, before starting a new build.
- Every account starts with 100 test credits. Bags of earlier builds are kept but not used.
- Going back is described in [persistence](docs/engineering/PERSISTENCE_STATUS.md#versions-and-rollback).

## Development log

Entries in the order they were written, oldest first. Later entries can replace earlier ones.

Added Comfort lifecycle, single-frame movement replay, migration inventory and read-only snapshot checks. No data format changes or live migration.

Added offline ENet loopback and event decoding, process-local Comfort authentication, snapshot v1 staging and recovery, account reconciliation, concurrent ledger tests and paired coordinate benchmarks. No live protocol switch or production migration.

Expanded directional decoding and private capture checks. Added authenticated ENet loopback with fragment loss, replay rejection and stale peer isolation.

Added Unix loopback service, a native ENet transport helper, new Kelp account registration and restart tests. Player data transfer is out of scope. Existing account archives remain separate.

Bound local password workers across request timeouts and added Clippy to PR validation. Documented the current Comfort integration and production acceptance dependencies.

Hardened native helper startup, IPC replies and per-peer send backpressure. Synced QA account directory metadata and covered concurrent registration.

Extended local ENet QA to verify two simultaneously authenticated clients with distinct server-assigned player IDs and movement responses.

Extended native loopback QA with movement, authenticated world exit and
re-entry, and a generated fragmented catalog. Restored normal queue checks
after ENet releases a catalog. Updated admission QA to issue game tickets
before opening gameplay connections.

Added private control v1 with account-wide logout by current refresh token.
The existing Nemo request format remains compatible for operations 1–4.

Pinned Comfort 1792ba9. Routed movement and despawn through Comfort integrity
and lifecycle APIs. Added REEF, separate observer rosters, macOS helper
confinement, a server-side workshop, optional PostgreSQL registration, a
Comfort ledger recovery fixture and an authenticated simulation benchmark.

Added bounded multi-process ENet movement and PostgreSQL crash recovery
tests. Recorded Ubuntu release measurements through 5,000 simulated
sessions and 48 paced ENet clients, including the failed 48-client burst.

Made the first position update reliable for each observer after world entry.
Added a dropped-datagram regression for the spawn, movement and removal sequence.

### World selection QA

Send verified GrowID before every world menu. Add opt-in synthetic ENet handoff and reject replay, expiration and revocation.

### Item delivery and GrowID

Added optional versioned Nemo CDN routing alongside ENet item refresh.
New GrowIDs retain their registered capitalization across login and resume.
Apply migration 002 to Kelp PostgreSQL v1 before starting this build.

### Internal Comfort QA

Pinned Comfort security/1.4-internal at c63b015. Package metadata still reports 1.2.0-rc.1.

### World directory

Fixed the misplaced player count in world selection. Added filter buttons, ranked active worlds, green owned listings and creation with ASCII alphanumeric names.

### Native world generation

Added repeatable rolling terrain, layered stone, soil and caves. Players
spawn separately near the center and use the current terrain on re-entry.

Internal QA advanced to Comfort security/1.4-internal revision 418e75e.

### Entrance and respawn

Added a main exit on a bedrock pedestal, a population notice after spawn,
and rate-limited respawn with reliable same-world position updates.

### Player checkpoints and starter inventory

Added /checkpoint, same-world restore, lava respawn and starter fist and
wrench snapshots. PostgreSQL listeners require migration 003 after 002.

### Native building QA

Fist harvests Dirt and Rock. Wrench inspects nearby tiles. Placement
consumes inventory, preserves backgrounds and updates same-world observers.
Supported stacks persist across world changes and listener restarts.

### Kelp Supply

Added native Store actions, Dirt and Rock packs, a one-time 100-credit QA
allowance and replay rejection. Apply PostgreSQL migration 004 before launch.

### Dialog studio

Added personal in-game panel editing, preview, reset and persisted themes.
Wrench inspection now opens a themed dialog. Apply migration 005.

### Kelp Supply tabs

Added Featured with daily WIB rotation, discounted Blocks, mixed Bundles,
History and themed `/receipts`. Migration 006 adds bounded purchase history.
Local QA reads earlier bag formats and writes KBG2.

Added the offline developer toolkit: core utilities, text, dialogs, messages, items, inventory, worlds with procedural generation and editing, entities, players, effects, commands, permissions, economy, gameplay definitions, social and moderation, events, durable storage and developer tools under `kelp-server dev`. Data formats and the protocol are unchanged. serde and serde_json became direct dependencies.

Added opt-in listener paths built on the toolkit: dialog studio, world terrain, and
storage of credits, bags and worlds in one crash-safe journal. All are off by
default. The new store is separate, existing QA records are not read or changed.

Added player trades, item behaviours, rivers, item reconciliation and the
`dev ledger-inspect` audit.

Extended the offline toolkit in a separate worktree. World generation has optional
strata, connected dungeons, sky islands and cave decoration, all off by default, so
existing seeds are unchanged. Added world surveys, seed search, compound editing
tools, stamp files, multiple choices, rules between dialog inputs, dialog templates,
player shops, auctions, items on the ground, health, chat channels, command flags,
durations and positions, a role builder and five developer tools. Added a random
model test for the economy and a test in which storage fails at every write. Running
auctions are stored so that a crash between a bid and its record loses neither. Added
`tools/qa_client.py`, a scripted client for explicit local addresses. The listener
and its defaults are unchanged.

Moved this branch to the unreleased Comfort 1.6 development at 566315e. A ledger
written by this build cannot be opened by older ones. Added an upgrade mode to
`tools/listener_qa.py`. See docs/reports/COMPATIBILITY_AUDIT.md.

World owners can decide who builds: roles, single rights, player limit, listing,
transfer with consent and an audit log, stored in the same journal as tiles and money.
Chat, friends, reports, sanctions, auctions, offers, trades and bulk building are now
reachable from the listener as commands. All of it is off by default. Added a consumer
for signed Nemo releases, `dev nemo-verify`, receipt archiving that respects running
auctions, auction cancellation, and the multiplayer checks `tools/world_qa.py` and
`tools/nemo_contract_qa.py`. The network helper also accepts inventory packets for
other players. See docs/reports/INTEGRATION_STATUS.md.

Bans now take effect: `/ban`, `/tempban` and `/unban` end sessions, refuse logins and
survive restarts. `/pardon` ends every overlapping sanction. Edits of one simulation step
share one journal entry, and clients see them once they are stored. Fixed a journal that
grew faster than it was trimmed and could prevent a start after a crash. Edits and
upkeep no longer hold up the simulation, silent clients of the control socket no longer
hold up logins, and simulation steps follow the clock. No format changed. See docs/reports/REVIEW_0_1.md.

Sessions of connected players are extended, so play no longer ends 15 minutes after
login. Logout, bans and new logins still end them. Closed reports are deleted after 90
days and ended sanctions after 365, with `KELP_QA_STORAGE`.

Purchases, changes of rights, `/fill` and entering a stored world no longer hold up the
simulation, with `KELP_QA_STORAGE`. Players hear of a change once it is stored. Journal
entries can now hold several receipts, which older builds refuse to read until a clean
shutdown has folded the journal.

Creating worlds, reports, sanctions, friends, checkpoints and dialog styles no longer hold
up the simulation. Changes are written after 10 ms instead of with the next step, which
halves the time until players see them. A write that times out can no longer arrive after
it was taken back, and a storage failure no longer stops the simulation. When too much is
pending, changes are refused with a message. The network helper has a new kind of reply
and must be rebuilt with the server. Added `tools/journal_compat.py`.

Storage, terrain and dialogs now have a single implementation without switches. Everyone
starts with 100 test credits. Bags of earlier builds are kept but not used, and an older
ledger is copied before it is opened. `KELP_QA_STORAGE`, `KELP_QA_DIALOGS` and
`KELP_QA_TERRAIN` accept `toolkit` for existing scripts and refuse other values. Commands
that name players look them up beside the simulation.

Pinned Comfort e1d92ab, the published 1.6 runtime. Its code equals the unpublished 566315e
used before, so stored data is not affected.

Kelp prints the fastest movement it accepted, as a basis for limits on speed. Added
`tools/soak.py` for runs of several hours.

Owned worlds are always protected, without a switch. Visitors need a role to build in
them. On Linux the network helper confines itself, and Kelp refuses to run with one that
is not confined. SIGTERM stops Kelp cleanly, and a control socket left by a crash no longer
prevents a start.

A browser logout after 15 minutes ends its game session, and never a newer one. Clients
can log in again without a form with `KELP_QA_NATIVE_RESUME=1`. The handoff uses one random
token instead of two numbers, so the helper and the test clients have to be rebuilt.

Pinned Comfort 1c00bbb, which fixes verified backups. Stored data is not affected.

Other machines can connect through a WireGuard interface on Linux, with `KELP_LISTEN` and
`KELP_TUNNEL`. Everything else is refused, because clients send login tickets unencrypted.
Connections and refused logins are limited by the real address. Unused tickets end after
two minutes instead of 15. The helper has to be rebuilt.

Reorganized the documentation, with an [index](docs/README.md), a security policy and
templates for issues and pull requests. Added NOTICE and the Apache text that A2NC is based
on. The license itself is unchanged.

New worlds have the layout of Wureta: level ground at half height, single rocks in the soil,
lava in the four rows above six rows of bedrock. Stored worlds keep their shape.

Added optional telemetry for Retro with `KELP_RETRO_DIR`: sessions, menus, worlds, movement,
bags, balances and step times, without identities. `tools/retro_qa.py` checks that all
changes of a bag and a balance add up. Refused packets of connected players are logged with
the reason.

Measured the features of Wureta and proposed an order in
[the feature matrix](docs/migration/WURETA_FEATURE_MATRIX.md).

Kelp Supply follows the layout of the Wureta store: Home with the deal of the day, tabs, and
for each pack what you get and what it is for. Packs and prices are unchanged.

Added dialogs for the profile of a player and for trades, with the wrench or `/profile`. Both
players see every change at once and confirm twice. If one of them leaves, the other is told.

Fixed what the first play with two stock clients showed. The bag is sent before the map, as in
Wureta. Avatars get skin and abilities. Others see direction, steps, jumps and stops of a
player, because the state and the speeds are passed on. Movement is no longer sent back to
the player who made it. A refused movement is answered with the true place instead of being
ignored, which had left both sides apart for good. Players are as large as they are drawn, 20
by 30 pixels, and fit into ways one tile high. The limit is a distance that grows with time,
20 tiles a second and 8 at most, instead of one tile for each step. Rebuild the helper.

Added `/menu` with pages for worlds, players, friends, the market, members, rights, settings and
reports, in the look of Kelp UI. The panels of older commands became pages. Added `/warp`,
`/home`, `/sethome`, `/respawn`, `/r`, `/me`, `/worlds`, `/stats`, `/time`, `/kick`, `/pull` and
`/world ban`. The server chooses the path to the network helper by the kind of packet, because a
small bundle in a short frame stopped the helper and with it the server.

Added 47 building blocks behind `KELP_QA_BLOCKS`: solid blocks, plants, platforms and walls for
the background, sold in Kelp Supply in packs of ten. Fist takes the front first and then the
wall behind it. The server compares their names with the item file at start. Bags hold 36 kinds
instead of four. The ledger has format 3: an older one is copied first, and older builds refuse
the new one.

With `KELP_QA_BLOCKS` a block takes as many punches as the item file says, for example 3 for
dirt and 10 for rock, and heals when nobody hits it for the time given there. Everyone in the
world sees the cracks. They are only in memory, and only the last punch is stored. Every punch
is checked for rights. The server now drops packets of a kind that the network helper does not
know, which had stopped both. Rebuild the helper.

Added farming with `KELP_QA_BLOCKS`. Breaking a block sometimes leaves its seed. Seeds grow into
trees by the clock, also while the server is down, two seeds mix into the one that the item file
names, and a ripe tree gives its fruit with a single punch. A tree uses the detail that a tile
could always have, so the format of worlds is unchanged. Older builds do not know seeds and
cannot open a bag with them.

Stock clients showed an empty bag, a gray avatar and "You must complete the tutorial first!".
Kelp now announces the large bag, sends balance, bag, enabled functions and then the menu when
the client asks with `enter_game`, or after 1.5 seconds, and sends country and badges with every
avatar. Buttons in dialogs stand on lines of their own, because custom ones covered each other.
After a failed save every kind of item is corrected in the bag, not only dirt and rock. Rebuild
the helper.

The player menu has the sixteen picture buttons of Wureta in the same order, then world, home,
backpack and credits. My worlds and trades work. The others say that their part is not here yet.
The menu of another player follows the order of Wureta. All dialogs share the colors of Kelp UI
unless a player has chosen their own.

Players gain experience for blocks they break and fruit they pluck, and levels with the amounts
of Wureta. The world hears of a new level. The player menu starts with the client's own bar for
it and has the lines of Wureta, with the time played. All dialogs are green now. Experience is
stored every 30 seconds and at the end, in the record `kelp-progress`, so a crash can cost the
last half minute of it, and nothing of value.

Trades use the client's own window: four places for any items, an amount for stacks, an accept
button for both that every change resets, and a last question for both. `/trade NAME` or the
wrench opens it, and a player can offer something before the other comes. The world reads what
was traded. The dialogs of the old trade are gone. `/trade give` with test credits still works.
Clothes that were traded away are taken off.

With `KELP_QA_BLOCKS` the items come from the item file: every plain block that has a seed, and
all clothes that players may trade. The file of client 5.63 gives 571 blocks and 491 clothes.
Items for staff, items nobody may trade and items made up by another server are left out. `/find`
looks for them by name or kind and sells them, `/wardrobe` and a double click in the bag put
clothes on. Everyone sees them, and they are still worn after a restart. The ledger got a record
`kelp-looks`. Once somebody owns such an item, the server needs that item file to start.

With `KELP_QA_REMEMBER_DAYS` browser logins last for days and survive a restart.

Added control operation 7, a login that says why it was refused. Nemo uses it to tell a missing
account from a wrong password.
