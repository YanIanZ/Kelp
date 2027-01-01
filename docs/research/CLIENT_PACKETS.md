# What the client does with each kind of packet

Read on 2027-01-01 from the disassembly of the stock client 5.63 for macOS, arm64 (SHA-256 of the
thin file: `4694dd39...afefbc`). Only behavior is noted here. No code, sound or picture was taken.

One function receives all game packets and branches on the byte with the kind. For each branch the
names of sounds in it were listed, without following calls into other functions. So a sound can be
missing here, but one that is listed is in that branch.

| Kind | Meaning | Sounds in the branch | Sent by Kelp |
|---|---|---|---|
| 3 | A player placed, planted or broke something | placed, planted, broken wood, rock, metal, glass | Since 2027-01-01 |
| 5 | The state of one tile | none | Yes |
| 6 | The state of many tiles | none | No |
| 8 | A block was hit | hit wood, rock, metal, glass, a switch | Yes |
| 12 | A ripe tree was plucked | the harvest, in a function it calls | Since 2027-01-01 |
| 14 | Items on the ground | a new item | Yes |
| 17 | An effect at a place | none | As `OnParticleEffect` |
| 29 | Not studied | a door, a teleport | No |
| 2, 7, 10, 11, 21, 23 to 26, 30, 43, 44 | Ignored when a server sends them | | No |

Kinds 27, 28, 32, 34 to 42 and 45 have a branch as well and were not studied.

**What follows from it:** until 2027-01-01 Kelp told of every change with kind 5 alone. Blocks then
appear and vanish without a sound or an animation. Kelp now sends 3 or 12 first and 5 after it,
which confirms the state. Wureta does the same for broken blocks.

How strong blocks are, how long trees grow, and what drops is not in the client. Those rules come
from the item file and from Wureta.
