# Doors, portals and path markers

Part of feature W10, written on 2026-12-30. State: verified by programs, not seen in a stock
client.

| | Rule |
|---|---|
| Which | Items of action 2 (doors) and 26 (portals), and the markers 1684 and 4446, if they have a seed and a rarity and can be traded |
| Set up | Wrench, then a question. Same rights and distance as for [signs](SIGNS.md) |
| Name | Up to 32 characters. Without one the door shows its world, followed by dots if there is an ID |
| Destination | `WORLD`, `WORLD:ID`, `:ID` for the same world, or nothing for the entrance of this world |
| ID | Up to 24 letters and digits, once per world. Only those who may build can see it |
| Locked | Only for those who may change objects. A new door is open |
| Go through | From at most 1.5 tiles away. Into another world every 3 seconds, with all checks of `/warp` |
| Unknown ID | The player arrives at the entrance and is told so |

A marker only has an ID. Clients take it for a sign, and get an empty one.

The name is the label of the tile, the rest is in its data (`door`, `to`, `id`). It is stored
like the text of a sign and part of `.kwrld` files.

Tiles with a door have the flag 0x00010000 and then: 1, the length in two bytes, the name and 8
for a locked door or 0. A client asks to enter with packet 7 and stands still until it gets
`OnSetFreezeState` and `OnZoomCamera`, as Wureta sends them.

The question has a checkbox, `add_checkbox|name|label|0 or 1`. It is the first one of the native
renderer. An answer without it is refused, so a door never opens by accident.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| A door to a world that does not exist creates it | Refused | Worlds are made in the world menu |
| Two doors can have one ID, the first one wins | Refused | Nobody could tell where a door leads |
| The ID is looked up before the player is let in | Afterwards | A closed world gives nothing away |
| Staff pass every locked door | Only rights in the world count | One rule |

## Password doors and gateways

Added on 2026-12-31.

| | Password Door, 762 | Gateway To Adventure, 1682 |
|---|---|---|
| Set up | Like a door, with a password of up to 24 letters and digits | Name, a story of up to 200 characters, and up to five ways with a button each |
| Go through | A question for the password. Case does not matter. Who may build is not asked | The story and a button for each way. One without a label shows its world, never an ID |
| Not set up yet | Stays shut for others | Leads nowhere |
| ID, lock | Like a door | Like a door |

- **The password** is stored as a digest with a random salt, so neither builders nor `.kwrld` files
  show it. Short ones can still be guessed by whoever has the file.
- **Five wrong passwords** make a player wait for a minute.
- **The answer** is checked again: distance, rights, and whether the way is still there.
- The client can move at once, before the question is answered.

| Wureta | Kelp | Reason |
|---|---|---|
| The password is readable in the file of the world | Only a digest | |
| Any number of guesses | Five a minute | |
| A new door without a password lets nobody in and does not say why | It says so | |
| A way of a gateway can take an item | Not built | Belongs to adventures, which do not exist here yet |

Not built: paid entry, and the sound of a door.
