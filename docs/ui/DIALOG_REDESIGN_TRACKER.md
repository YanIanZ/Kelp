# Redesign of the dialogs

Counts from `tools/wureta_dialogs.py` at Wureta a8616c1: 379 fixed identifiers, 30 dynamic
families, 566 screens, 516 of them with a caller. The list itself describes a private
repository, so it is generated next to this file and is not in Git.

A stage counts only what is finished. A concept is not an implementation.

| Phase | Family | Screens | Designed | Implemented | Seen in a client | Stage |
|---|---|--:|--:|--:|--:|---|
| A | Player profile | 19 | 2 | 2 | 0 | Own and other profile: AUTOMATED_TESTED. 17 DISCOVERED |
| B | Trade | 9 | 3 | 3 | 0 | Offers, amounts and last check: AUTOMATED_TESTED. 6 DISCOVERED, four of them price lists |
| C | Shop | 74 | 1 | 1 | 0 | The store page follows Wureta: AUTOMATED_TESTED. The other 73 are DISCOVERED |
| D | Inventory and items | 52 | 0 | 0 | 0 | DISCOVERED |
| E | Economy and marketplace | 45 | 0 | 0 | 0 | DISCOVERED |
| F | World and ownership | 66 | 0 | 0 | 0 | DISCOVERED |
| G | Social and guild | 60 | 0 | 0 | 0 | DISCOVERED |
| H | Progression and events | 74 | 0 | 0 | 0 | DISCOVERED |
| I | Activities and interactive items | 92 | 0 | 0 | 0 | DISCOVERED |
| J | Account and system | 18 | 0 | 0 | 0 | DISCOVERED |
| K | Staff and administration | 57 | 0 | 0 | 0 | DISCOVERED |

The phase of a screen is guessed from its name and file. Disabled, deprecated and
experimental dialogs cannot be told apart in the source and are unknown.
