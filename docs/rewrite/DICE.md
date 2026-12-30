# Dice, and rock, paper, scissors

Part of features W07 and W10, written on 2026-12-31. State: verified by programs, not seen in a
stock client.

Wureta draws a number from 0 to 5 with every punch and lets clients roll to it. Everything else here,
from the list of throws to contests and duels, is new.

| | Dice Block (456) | Roshambo Block (1300) |
|---|---|---|
| A punch | Rolls 1 to 6 | Shows rock, paper or scissors |
| Who | Everyone, unless the owner turns it off | The same |
| Pause | 2 seconds between two throws | The same |
| The wrench | The last 10 throws with names, for everyone | The same |
| Together | A contest: one throw each, up to 50 players, the highest number wins, equals share it | Whoever answers a hand within 30 seconds plays against it. Both are told who won |

- **The owner** starts and ends a contest from the page. Everyone in the world hears of both. Whoever
  is muted cannot start one.
- **Fair:** the server draws each number. The throw is stored with the tile before anybody sees it,
  so a crash cannot take back a bad one.
- **Breaking:** a punch that throws does no damage. Quick punches in between do, for those who may
  build. Everything on it is gone with the tile.
- **Nothing can be staked.** There is no prize, and Kelp moves no goods. Whether games for gems
  should exist is a decision of the owner (W19).

## Storage and packets

Everything is in the data of the tile (`dice`), as one journal entry with the change of the world, and
part of `.kwrld` files. Clients get the flag 0x00010000, the kind 8 and one byte for the face, from
zero.

A throw is sent like a crack, with packet 8: no damage, and the face in byte 3 of the header. Wureta
does the same, and clients should roll by themselves. Whoever enters later sees the face in the tile. The order of the faces was compared with the pictures of client 5.63: 1 to 6, and rock,
paper, scissors.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Every punch rolls and does damage | A roll does no damage, and there is a pause | Playing would break the dice |
| Nothing tells afterwards what was rolled | The last 10 throws | Nobody can claim another number |

## Limits

- How the roll looks was not seen in a client.
- Two throws of different players that arrive in one moment count one after the other. The second one
  is told that it is still rolling.
