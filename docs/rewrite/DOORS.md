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

Not built: the password door (762), the gateway with five destinations (1682), paid entry, and
the sound of a door.
