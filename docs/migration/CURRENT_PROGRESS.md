# Progress of the migration

Reference: Wureta a8616c1. Started on 2026-12-30. Begin here, then read the
[feature matrix](WURETA_FEATURE_MATRIX.md) with the decision for each of the 42 systems.

<!-- counts: begin -->
| | Found | Eligible | Verified by programs | Partial | Not started | Share verified |
|---|--:|--:|--:|--:|--:|--:|
| Systems | 42 | 39 | 7 | 17 | 15 | 17.9 % |
| Commands | 279 | 279 | 21 | 0 | 258 | 7.5 % |
| Screens | 566 | 566 | 37 | 0 | 529 | 6.5 % |
| Kinds of blocks | 78 | 78 | 21 | 18 | 39 | 26.9 % |
<!-- counts: end -->

- **Systems** are the 42 groups of the matrix. **Commands** are the entries of the table of
  commands. **Kinds of blocks** are the categories of items. **Screens** are dialogs, counted
  for each function that builds one.
- Eligible leaves out what waits for the owner and what belongs to Nemo.
- Verified means that programs with real connections checked it. **Nothing here was seen in a
  stock client yet**, so the number of features verified in a client is 0.
- Partial means that players can use some of it. The groups overlap, so there is no total.
- "Not started" includes entries that nobody has read in detail. Their fields are null in the
  JSON.

The numbers come from `tools/wureta_migration.py`. It stops if it cannot read a command, or if
no test client types a command that is listed as verified.

## Done in this phase

| System | Players can | Missing |
|---|---|---|
| W07 Break and place | Break 810 blocks with the number of punches of the item file, with cracks that heal. Hazards, checkpoints, switches, gates, dice and [weather machines](../rewrite/WEATHER.md) | Tools that help, steam, machines |
| W04 Items | Look for and buy 810 blocks and 593 clothes from the item file | Blocks with functions, consumables, prices by the owner |
| W14 Trades | Trade any items in the client's own window | World keys, history, price check |
| W20 Clothes | Buy and wear them, others see it | Effects, skins, colors, sets |
| W09 The ground | Drop, trash and pick up, also after a crash. Blocks and trees leave their goods there | Trash for gems, edited drops |
| W10 Signs and doors | Signs, bulletin boards and mailboxes. Doors, portals and path markers with destinations, locks and passwords. The gateway with five ways | Paid entry |
| W25 Profile | Set a status, wear titles from level 125 and 250, keep notes | 16 titles, billboard, looks of the wrench |
| W08 Seeds and trees | Find, plant, mix and harvest the seeds of these blocks, with gems | Farmable blocks, other providers, a tree that others see ripen without entering again |

## Next

1. The other kinds of blocks that clients expect bytes for.

## Files

| File | In Git |
|---|---|
| [Behavioral changes](BEHAVIORAL_CHANGES.md), [deferred](DEFERRED_FEATURES.md), [dependencies](DEPENDENCY_GRAPH.md), [regressions](REGRESSION_REPORT.md) | Yes |
| Complete, command, dialog and block inventory | No, they describe a private repository. Make them with the tool and `--write` |
