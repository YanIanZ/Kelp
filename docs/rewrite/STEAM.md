# Steam

R03.03, written on 2027-01-01. State: verified by programs, not seen in a stock client.

Machines that set off other machines. Needs `KELP_QA_BLOCKS` and `KELP_QA_ITEMS`.

| | Blocks | Rule |
|---|---|---|
| Give steam | Steam Stomper, Steam Revolver | Somebody lands on a stomper, and steam goes down. Somebody runs through a revolver, and it goes up |
| Lead it | Tubes, Gear, Pipe | Straight on, or else to the right, or else to the left |
| One way only | Piston, Bellows, Lifter Piston, Riser Bellows, Crank | From side to side, or up and down. A punch turns the crank |
| Choose | Crossover, three Funnels, Valve, Scrambler, Collector | Two ways that do not meet, three ways into one, each side in turn, any way by chance, and all ways at once when there is enough |
| Do something | Lamp for 10 seconds, Vent and Launcher for 3, Spikes, Door | Lamps and spikes only take steam from below. A vent burns and spikes hurt whoever touches them |

## Rules

- **No work is left waiting.** One burst is worked out at once and stored as one change of the world.
  A block that breaks or a server that stops leaves nothing to clean up. What lasts for some seconds
  is stored with the time it ends.
- **Limits:** a stream passes 49 blocks, one burst 256 together, and one step of the simulation takes
  8 bursts in all worlds. A block rests for 0.3 seconds. More is left out, like a jump that missed.
- **Circles** end where steam would go through a block the same way a second time.
- **Owners:** anybody may jump on a stomper. Steam stays within the area of one lock, or outside of
  all of them, so nobody moves the doors of somebody else. Punching a crank or a door takes the right
  to change objects.
- **Nobody is shut in:** a door does not close on somebody, and spikes do not come up under them.

## Not built

- **Steam Engine and Steam Organ.** Clients expect more bytes with these tiles, and the only
  description of them is a guess. A wrong one can stop a client.
- **The moving picture of steam** (packet 32). Its layout is a guess as well. Clients see what steam
  changes, not the steam itself, unless they draw it on their own.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Every steam block is looked at once a second | Only blocks that are on, in memory | Work grows with steam, not with worlds |
| Steam goes into areas of other owners | It stops there | Rights |
| Packets of clients let steam out | Only what the server sees of a movement | A changed client could open doors from anywhere |
