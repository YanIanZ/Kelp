# Mail

Part of W24. Letters reach players who are away. `/mail` shows them.
They need `KELP_QA_SOCIAL`, goods in them `KELP_QA_MARKET` as well.

| | |
|---|---|
| Write | `/mail to NAME` opens a page, `/mail write NAME TEXT` sends at once. Up to 200 characters |
| Goods | `/mail pack NAME` for a friend: one kind of item, up to 200, with a few words |
| Gems | `/mail gems NAME AMOUNT` sends gems only, `/mail pack NAME` offers "Send only gems" and a purse field with the goods |
| Read | The newest first. Who logs in is told how many are new |
| Delete | Not while goods wait in it |

## Rules

- **Limits:** 50 letters without goods, 5 unread ones from the same player, one letter every five
  seconds. A full mailbox gives up the oldest letter that was read, or refuses. 20 parcels can wait.
- **Age:** letters go after 30 days. Those whose goods wait stay.
- **Ignoring:** no letter arrives, and the sender is not told. Goods go to friends only. Whoever is
  muted cannot write, and whoever may not trade cannot send goods.
- **Gems:** they leave the purse in the same entry that moves the goods, or in one entry of their
  own. A purse without enough gems refuses, and so does one that is too full. Both sides are shown
  what they now hold. Gems with goods arrive when the goods are taken.

## How goods stay safe

Goods move into a container that belongs to the receiver, in one commit with its receipt. The
letter is stored after that and only names the container and its revision. Whether goods still
wait is always read from the ledger, never from the letter.

| The server stops | Afterwards |
|---|---|
| Before the goods are stored | The sender has them. There is no letter |
| Between goods and letter | The list offers the goods "without a letter" |
| Between taking and the note about it | The letter says that they were taken |
| Before the letter of a gem gift is stored | The gems are in the purse of the receiver. There is no letter about it |

Gems that wait with goods are a balance of their own, named after the container. They count as
gems that exist, and do not depend on any receipt, which the ledger may drop after a while.

A container is used again for the next parcel. An old letter names another revision and cannot
open it.

Each account has one record. Several players may write to it at the same time: every change is
made on what is there by then, and repeated if somebody was faster.

## Different from Wureta

Wureta has a mailbox window of the client, with letters of the server and rewards. Kelp draws
its own pages. The window needs a check with a stock client first. The bank of W24 waits for a
decision of the owner.
