# Signs

Part of feature W10, written on 2026-12-30. State: verified by programs, not seen in a stock
client.

| | Rule |
|---|---|
| Which | Items of action 10 that have a seed and a rarity and can be traded. Path markers are left out, because they name destinations of doors |
| Place | Like a decoration. A new sign says nothing |
| Write | Wrench, then a question. Needs the right to change objects and at most 4 tiles of distance, both when it is asked and when it is answered |
| Text | One line of up to 128 characters, with codes for colors. A vertical bar brings the question back |
| Read | Clients show the text by themselves. The wrench of others opens the inspector |
| Muted players | Cannot write |
| Break | The text is gone. A wall that is put behind a sign changes nothing |

The text is the label of the tile. It is stored as one journal entry with the change of the
world and is part of `.kwrld` files.

Tiles with a sign have the flag 0x00010000 and then: 2, the length in two bytes, the text and
four bytes of 255. This follows a capture in Wureta of an official server.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| 5 tiles of distance on both axes | 4 tiles in a circle, as for all tools | One rule |
| Whoever is muted can write | Refused | Signs are read by everyone |

Not built: path markers, doors with destinations, bulletin boards, mailboxes. Nothing filters
words. Reports of a sign do not exist.
