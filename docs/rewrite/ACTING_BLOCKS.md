# Blocks that act

Part of features W07 and W10, written on 2026-12-30. State: verified by programs, not seen in a
stock client.

| | Items of the item file | Rule |
|---|---|---|
| Hazards | Actions 6, 16 and 25 that stop players | Whoever stands on one is sent back at once, as with lava. Clients report spikes that are touched from the side with `respawn_spike` |
| Checkpoints | Action 27 | Touching one from at most 1.5 tiles away makes it the place to come back to, until the player leaves the world. It goes before `/checkpoint` and the entrance |
| Switches | Actions 12, 31 and 122 | A punch turns them on or off. A new one is off |
| Gates | Actions 31 and 32 with collision 4 | Closed ones stop players, a punch opens or closes them. They do not close on somebody |
| Bouncing, sliding, sounds, pictures | Actions 7, 11, 21, 22, 24 and 29 | Clients do this by themselves. For the server they are plain blocks |

- **Rights:** only those who may break blocks and change objects can turn a switch.
- **Punches count as damage.** Several in a row break a switch, like any other block. A punch that
  breaks it does not turn it.
- **The wrench** shows whether a switch is on.
- **A checkpoint does not count** if it is gone, or if there is a hazard right below it. Otherwise a
  player could die for ever.

## Storage and packets

The state is in the data of the tile (`switch`). It is stored in one journal entry with the change of
the world, so a gate cannot look open and stop players after a crash. It is part of `.kwrld` files.

A tile that is on has the flag 0x00400000 and no further bytes. A client asks for a checkpoint with
packet 7, like for a door, and gets `SetRespawnPos` with the number of the tile.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| A hazard kills after three packets | At once | The rule for lava in Kelp. Packets are no measure of time |
| Switches are read, but no punch was found that turns them | A punch turns them | They would be decoration |

## Limits

- A changed client can stay silent about spikes at its side. The server only sees who stands on them.
- Whether a jump from a trampoline stays below the speed limit of 20 tiles each second was not
  measured. If not, the player is put back.
- Six items that the item file calls deadly are plain blocks, as in Wureta: 454, 1128, 1520, 1706,
  2748 and 14906.

[Dice](DICE.md) have a page of their own.

[Steam](STEAM.md) has a page of its own as well.

Not built: adventure items, blocks that push, backgrounds with a switch, and things
kept in chests.
