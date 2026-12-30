# Redesign of the dialogs

Counts from `tools/wureta_dialogs.py` at Wureta a8616c1: 379 fixed identifiers, 30 dynamic
families, 566 screens, 516 of them with a caller. The list itself describes a private
repository, so it is generated next to this file and is not in Git.

A stage counts only what is finished. A concept is not an implementation.

| Phase | Family | Screens | Designed | Implemented | Seen in a client | Stage |
|---|---|--:|--:|--:|--:|---|
| A | Player profile | 19 | 4 | 4 | 0 | Own and other profile, status and notebook: AUTOMATED_TESTED. 15 DISCOVERED |
| B | Trade | 9 | 3 | 3 | 0 | Offers, amounts and last check: AUTOMATED_TESTED. 6 DISCOVERED, four of them price lists |
| C | Shop | 74 | 1 | 1 | 0 | The store page follows Wureta: AUTOMATED_TESTED. The other 73 are DISCOVERED |
| D | Inventory and items | 52 | 0 | 0 | 0 | DISCOVERED |
| E | Economy and marketplace | 45 | 0 | 0 | 0 | DISCOVERED |
| F | World and ownership | 66 | 0 | 0 | 0 | DISCOVERED |
| G | Social and guild | 60 | 0 | 0 | 0 | DISCOVERED |
| H | Progression and events | 74 | 1 | 1 | 0 | Titles: AUTOMATED_TESTED. 73 DISCOVERED |
| I | Activities and interactive items | 92 | 0 | 0 | 0 | DISCOVERED |
| J | Account and system | 18 | 0 | 0 | 0 | DISCOVERED |
| K | Staff and administration | 57 | 0 | 0 | 0 | DISCOVERED |

The phase of a screen is guessed from its name and file. Disabled, deprecated and
experimental dialogs cannot be told apart in the source and are unknown.

## Pages without a counterpart in the count

Kelp has 26 more pages behind `/menu` in `src/listener/menus.rs`. They follow the features
of Kelp and not single screens of Wureta, so the table does not count them.
All are AUTOMATED_TESTED, and **none was seen in a stock client**.

| Family | Pages |
|---|---|
| World | World, settings, members, one member, single rights, changes, give away, accept, list of worlds |
| Social | Players here, friends, ignored players, one contact, message, report |
| Market | Overview, auctions, one auction, new auction, offers, one offer, new offer |
| System | Menu, commands |
| Staff | Reports and one report with sanctions |

The other screens wait for features that Kelp does not have. Most need the registry of items
([W04](../migration/WURETA_FEATURE_MATRIX.md)): inventory, clothing, vending, machines, guilds,
quests and events. A dialog without its feature is not built.
