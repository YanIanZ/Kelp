# Features of Wureta and their way into Kelp

Wureta is the reference for what features do, not for how they are built. No player data,
passwords or balances are taken over. The [preservation matrix](../INVENTORY.md) lists the
checks for each area, this document the decisions and the order.

## How to read it

- Files, lines, tests and use are counted by `tools/wureta_inventory.py LEGACY_SRC --write`.
  "Used" is the number of files with a public function that another file names. It does not
  show that a feature works.
- Decision, needs and target are proposals of 2026-12-30. "In Kelp today" says
  "not connected" for library code that players cannot reach.
- Nothing here was compared with a running Wureta. No row is verified.

**No code is copied.** Wureta describes itself as a one-to-one port of the C++ server GTYD,
and the origin and license of that code are not documented. Until the owner has clarified
this, a feature is specified from its behavior and written new. For the same reason no row
has the decision REUSE.

## Matrix

<!-- table: begin -->
| ID | Feature | Files | Lines | Tests | Used | Decision | In Kelp today | Needs | Target |
|---|---|--:|--:|--:|--:|---|---|---|---|
| W01 | Transport, framing, relay | 15 | 9,199 | 98 | 14 | REPLACE | `native/enet_host.c`, `protocol` | - | Done |
| W02 | Login, guest, rename, passwords | 7 | 1,651 | 23 | 7 | REPLACE | Login and sessions. No guests, no rename | - | 0.9.7 |
| W03 | Account storage | 4 | 3,661 | 35 | 4 | REPLACE | `listener::ledger`, `accounts` | - | Done |
| W04 | Item definitions and catalog files | 13 | 6,269 | 61 | 12 | REWRITE | Four fixed items | Catalog release from Nemo | 0.9.4 |
| W05 | World state, snapshots, loops | 10 | 14,948 | 141 | 10 | ALREADY_PRESENT | `worlds`, `listener::arrivals` | - | Done |
| W06 | World generation | 1 | 1,279 | 13 | 1 | ALREADY_PRESENT | `worlds::generation` | - | Done |
| W07 | Break and place | 3 | 2,898 | 16 | 3 | REWRITE | One hit, four items | W04 | 0.9.4 |
| W08 | Seeds, trees, yields | 4 | 4,133 | 32 | 4 | REWRITE | `gameplay` growth rules, not connected | W04, W07 | 0.9.4 |
| W09 | Drop and pickup | 6 | 3,349 | 24 | 6 | REWRITE | `entities`, not connected | W04 | 0.9.4 |
| W10 | Doors, signs, portals | 6 | 3,532 | 19 | 5 | ADAPT | EXIT door only | W04, W07 | 0.9.3 |
| W11 | Locks, access, VIP | 3 | 3,658 | 13 | 3 | ADAPT | Rights for a whole world | W04. Areas inside a world | 0.9.5 |
| W12 | Vending | 2 | 3,381 | 14 | 2 | REWRITE | `economy::shops`, not connected | W04, W11 | 0.9.5 |
| W13 | Machines and recipes | 7 | 9,079 | 39 | 6 | DEFER | `gameplay` recipes, not connected | W04, W07 | After 1.0 |
| W14 | Trades | 2 | 2,610 | 23 | 2 | ALREADY_PRESENT | `/trade`, behind `KELP_QA_MARKET` | Client's own trade window | 0.9.5 |
| W15 | Auctions and marketplace | 3 | 4,649 | 34 | 3 | ALREADY_PRESENT | `/auction`, `/offer`, behind a flag | - | 0.9.5 |
| W16 | Locks as currency, bank, gems | 4 | 3,552 | 22 | 4 | REWRITE | Test credits | W04. Decision about currencies | 0.9.5 |
| W17 | Store and daily deals | 10 | 10,940 | 76 | 9 | ADAPT | Kelp Supply | W04 | 0.9.5 |
| W18 | Real payments, supporter | 3 | 3,246 | 13 | 3 | DEFER | None | Legal and owner decision | After 1.0 |
| W19 | Casino and number games | 2 | 984 | 5 | 2 | REMOVE_WITH_OWNER_APPROVAL | None | Owner decision | Not planned |
| W20 | Clothing, wardrobe, equipment | 6 | 4,301 | 28 | 6 | REWRITE | `inventory` equipment, not connected | W04. Authorized looks | 0.9.4 |
| W21 | Consumables, effects | 6 | 10,335 | 41 | 6 | DEFER | `effects`, not connected | W04, W09 | After 1.0 |
| W22 | Chat, friends, messages, blocking | 3 | 2,870 | 10 | 3 | ALREADY_PRESENT | `KELP_QA_SOCIAL` | - | 0.9.6 |
| W23 | Guilds | 6 | 15,779 | 29 | 6 | DEFER | `social` groups, not connected | W22 | After 1.0 |
| W24 | Mail, mentoring, marriage | 5 | 3,885 | 36 | 5 | DEFER | `social` mail, not connected | W22 | After 1.0 |
| W25 | Profile, presence, self wrench | 6 | 4,604 | 41 | 6 | ADAPT | Name and wrench on tiles | - | 0.9.6 |
| W26 | Moderation | 3 | 3,469 | 13 | 3 | ALREADY_PRESENT | Bans, sanctions, reports | - | 0.9.6 |
| W27 | Staff commands, console, panel | 10 | 18,418 | 61 | 9 | REWRITE | `/fill`, `/void-auction` | Each command reviewed alone | 0.9.6 |
| W28 | Anticheat, flood limits | 11 | 10,291 | 74 | 11 | REPLACE | Limits in `motion`, `listener::door` | Comfort | 0.9.7 |
| W29 | Dialog layout, themes, sidebar | 13 | 15,084 | 116 | 11 | REPLACE | `dialogs` | - | Done |
| W30 | World menu and notices | 4 | 5,569 | 28 | 4 | ADAPT | Menu with four lists | - | 0.9.6 |
| W31 | Quests, achievements, goals | 7 | 8,540 | 69 | 7 | DEFER | `gameplay`, not connected | W04, W09 | After 1.0 |
| W32 | Events, seasons, rankings | 18 | 18,698 | 88 | 18 | DEFER | `events` schedule | W31 | After 1.0 |
| W33 | Carnival, minigames, mines, Startopia | 14 | 15,843 | 112 | 14 | DEFER | None | W31 | After 1.0 |
| W34 | Fishing | 4 | 2,742 | 17 | 4 | DEFER | None | W04, W09 | After 1.0 |
| W35 | Surgery, hospital | 2 | 3,970 | 22 | 2 | DEFER | None | W04 | After 1.0 |
| W36 | Pets and pet battles | 4 | 4,350 | 22 | 4 | DEFER | None | W04 | After 1.0 |
| W37 | Dungeons | 6 | 4,350 | 36 | 6 | DEFER | Generated rooms only | W21 | After 1.0 |
| W38 | NPCs, salesman | 2 | 4,292 | 18 | 2 | DEFER | `entities`, not connected | W17 | After 1.0 |
| W39 | Lua scripts and hosts | 14 | 13,928 | 119 | 13 | DEFER | None | Sandbox and limits | After 1.0 |
| W40 | Gadgets, voice | 4 | 1,928 | 22 | 4 | DEFER | None | - | After 1.0 |
| W41 | Client updates, content delivery | 2 | 339 | 9 | 2 | REPLACE | Nemo | - | Nemo |
| W42 | Configuration, logs, diagnostics | 11 | 3,222 | 50 | 9 | REPLACE | `base`, Comfort | - | Done |

42 features, 266 files, 269,825 lines. ADAPT 5, ALREADY_PRESENT 6, DEFER 15, REMOVE_WITH_OWNER_APPROVAL 1, REPLACE 7, REWRITE 8.
Files without a feature: 0.
<!-- table: end -->

## Order

1. **W04 comes first.** Kelp knows four items. Breaking, farming, dropping, clothing, locks
   and vending all need a registry of items that is filled from a verified release of Nemo.
2. W07, W09, W08: break and place with hardness, drops on the ground, seeds.
3. W10, W20, W11: doors, clothing, protected areas inside a world.
4. W16, W12, W14, W15, W17: currencies, vending, trades, auctions, store.
5. W22, W25, W26, W27, W30: the social side and staff commands.

The market and other optional content stay frozen until 0.9.0 is declared, see the
[roadmap](../../ROADMAP.md).

## Definition of done for a row

Behavior written down before the code, a test for each rule, a crash at every write for
anything with value, rights checked on the server, two players who see the same, the time
of a step measured, and a line in the client checklist.

## Decisions for the owner

| Row | Question |
|---|---|
| All | Where does the code of GTYD come from, and under which license? |
| W16 | Which currencies does Kelp have, and what are they worth in each other? |
| W18 | Real payments at all? They need legal advice first |
| W19 | May the casino games be dropped? |
