# Boards and mailboxes

Part of feature W10, written on 2026-12-31. State: verified by programs, not seen in a stock
client.

| | Bulletin board, guestbook | Mailbox, blue mailbox |
|---|---|---|
| Items | Action 34 | Action 33. The blue one stops players |
| Who reads | Everyone | Those who may change objects here |
| Who writes | Everyone, unless the owner turns it off | Everyone |
| Most entries | 21. One more takes the place of the oldest | 20. One more is refused |
| Of one visitor | 3 | 3 |
| Owner | Removes single posts, clears all, hides names | Empties it |
| Punch | Nothing | Tells how many letters are in it |

- **Text:** 3 to 99 characters on one line. Whoever is muted cannot write.
- **Distance:** at most 4 tiles, when the page is opened and again when it is answered.
- **Breaking** one takes everything on it along.
- **Without an owner** a world lets everyone change objects, so everyone reads the letters there.

## Storage and packets

Everything is in the data of the tile (`board`), as one journal entry with the change of the
world, and part of `.kwrld` files. A page sends what to do, not a whole board. It is applied to
what is there by then, so an old page cannot undo what others wrote.

Clients always read more bytes for these two actions. They get an empty sign, as in captures
of an official server. A mailbox with letters has the flag 0x00400000 as well.

Posts that can be removed use `add_label_with_icon_button`, where the picture is the button.

## Different from Wureta, on purpose

| Wureta | Kelp | Reason |
|---|---|---|
| Limits are only checked when the page is drawn | Checked when something is added | A changed client could fill a board |
| A visitor can post although the owner turned it off, with a page made by hand | Refused | The same |
| A full board drops the oldest post of the world, perhaps from another board | The oldest of this board | An error |
| Posts stay in the world after the board is broken and show up on the next one | Gone with the tile | An error, and letters are private |
| Own posts are counted by name | By account | Names can be alike |
| With hidden names the owner cannot remove posts | Can | Nothing says why not |
| Colors in posts are drawn | Shown as plain characters | Nobody can imitate another line |

The item Letter (660) has action 34 too, but is only the picture beside a post.

Not built: reports of a post, and a filter for words.
