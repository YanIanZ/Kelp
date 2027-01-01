# Status, titles and notebook

Part of W25 and of the player menu. Kept for each account as one record, see
[persistence](../engineering/PERSISTENCE_STATUS.md). It is read with the login.

| Part | Command | Player menu | Who sees it |
|---|---|---|---|
| Status: online, busy or away | `/status busy` | Set Online Status | Friends in their list, and whoever opens the profile |
| Titles | `/title`, `/title badge`, `/title black`, `/title gardener`, `/title green`, `/title planner`, `/title salt`, `/title curator` | Title | Everyone in the world |
| Notebook, 5 pages of 256 characters | `/notes` | Notebook | Nobody else |

- **Titles** need a level or a [mission](MISSIONS.md): 125 for the badge and 250 for the black name, as
  in Wureta, and Garden Keeper for the words after a name. This is checked when a title is put
  on and each time it is shown. Of titles with words only one is worn at a time.
- **Titles from achievements** (R10.03): Green Fingers for `harvested-1`, Town Planner for
  `placed-2`, Old Salt for `caught-2` and Curator for `kinds-3`, as in
  [MISSIONS.md](MISSIONS.md). The right is asked of the achievements every time a name
  is drawn and never stored, so a name loses its words as soon as the achievement is gone,
  and every watcher sees the same. The choice itself stays in the record.
- **Not built yet:** a title that lasts a season (T06) and the champion of a season (T10),
  waiting for R09.02 (seasons).
- **A change** counts once it is stored. Then the player gets an answer, and others in the
  world get a new name and badge. A second change before that is refused.
- **A new line** in a note is written as `(CR)`. The `<CR>` of Wureta works as well. The sign
  `|` is refused, because clients separate fields with it.

## Favorite worlds and outfits

Since 2026-12-31. Both are part of the same small record, so they are there after a login on any
device.

| Command | What it does |
|---|---|
| `/favorites` | The list, with players inside. Also under Worlds, and first in the menu of worlds |
| `/favorite add [WORLD]`, `/favorite remove [WORLD]` | Without a name it is the world you are in |
| `/outfits` | Clothes kept under a name, also in the wardrobe |
| `/outfit save NAME`, `/outfit wear NAME`, `/outfit remove NAME` | Wearing takes off everything else |

- 12 worlds and 6 outfits. Adding or removing twice changes nothing more. A full list refuses
  another entry and never drops an old one.
- A world that is not listed looks like one that does not exist, unless you are in it or own it.
  Nobody is counted in it either.
- An outfit is only a list. What is not in the bag any more is left out, and the answer names it.
  Abilities follow what is worn, so nothing of the clothes before remains.

## Different from Wureta

| Wureta | Kelp | Reason |
|---|---|---|
| Three boxes to tick for the status | One button for each other status | Only one can be true |
| Titles that are missing are left out | Shown with the level they need | Players know what to play for |
| 18 titles | 7 | The others need events, roles or purchases that Kelp does not have, or a season |

Not here yet: the billboard, which needs vending, and other looks of the wrench.

A status says nothing to the server. A busy player still gets messages and requests.
