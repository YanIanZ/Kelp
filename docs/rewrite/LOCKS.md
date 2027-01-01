# Locks for a part of a world

Feature W11, written on 2026-12-31. State: verified by programs, not seen in a stock client.

| Lock | Item | Tiles | Gems |
|---|---|--:|--:|
| Small Lock | 202 | 10 | 50 |
| Big Lock | 204 | 48 | 150 |
| Huge Lock | 206 | 200 | 400 |
| Builder's Lock | 4994 | 200 | 400 |

- **Placing** takes the right to manage locks. In the public worlds everyone has it.
- **The tiles** are the nearest ones that can be reached from the lock, without the entrance,
  other locks and their tiles. Two areas never overlap.
- **Inside** the rules of the lock replace those of the world. Its owner and the players on its
  list build there, all others do not, even if they may build in the rest of the world. The owner
  of the world may do everything, and whoever is banned from it nothing.
- **The wrench** opens the page: add players who are here, remove them, open it for everyone, leave
  out empty air, and choose the tiles again. Members can give up their access.
- **Access for a time** ends by itself after 1 to 720 hours, at most a second late. Both are told.
  To change the time, remove and add the player. The end is stored, so it also holds after a restart.
- **A Builder's Lock** lets everyone else only build or only break. Members can do both unless
  "Admins Are Limited" is on.
- **Breaking** takes the owner of the lock or of the world. The lock goes into the bag. Without room
  it stays.

Only the owner of a world sells or shows goods in it, also inside an area. Those containers belong
to the world.

## Storage and packets

The area is part of the detail of the lock (`worlds::Area`), so journal, crash recovery and `.kwrld`
files have it without anything new. The end of an access is a change in the journal like any other,
so a replay gives the same result at any time. Builds of before 2026-12-31 refuse worlds in which
somebody has access for a time. The server chooses the tiles, clients never name them. Copies
of worlds come without areas.

Clients get kind 15 with the numbers of the tiles, then the lock with type 3: settings, owner,
number of names, the speed of the music, members, level, time. Every tile under a lock carries
flag `0x20000` and the number of the lock before its other bytes. `confirm_edits` adds that in one
place, so no feature can forget it.

The owner and the members are numbers made from their names, `logon::user`. The same number is the
`userID` of a player since this change. Before, it was a number that changed with every login.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Searches in four directions, with many special cases | Nearest tiles first | Areas are round and can be predicted |
| A Builder's Lock ignores "Admins Are Limited" | The option works | The code never reads it |
| Offers access, which the other one accepts in their own menu | Adds players at once | Access can only help them, and they can give it up |
| A lock inside one's own area covers nothing | Refused | It would be wasted |
| Tiles that a lock loses stay marked for clients until they enter again | Sent at once | They would look locked |

## Not built yet

World Locks on a world. They and Diamond Locks are items for [trades and machines](VENDING.md), and the
store sells them. A world belongs to whoever enters it first, and `/world` has its
settings. Guild Locks need guilds. Locks do not disappear when their owner stays away.
