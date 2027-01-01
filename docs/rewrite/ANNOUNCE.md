# Announcements

R01.03. A player says something to everyone online, for gems. Needs `KELP_QA_SOCIAL`. State:
verified by programs, not seen in a stock client.

| | |
|---|---|
| `/announce TEXT`, `/sb TEXT` | A page with the text, the price and how many others would read it. Costs nothing |
| `/announce-send TEXT`, or the button on the page | Pays 25 gems. The line goes out 10 seconds later |
| `/announce-cancel` | Takes it back while it waits. Afterwards it is too late |

## Rules

- **Pause:** five minutes after a line was read, and one waiting line for each player. 20 can wait.
- **World:** the line names the world of the sender, unless it is hidden from the menu.
- **Ignoring:** whoever ignores the sender does not read it. The page counts without them.
- **Muted** players cannot announce. Who is muted while a line waits gets the gems back.

## How the price stays safe

The gems are set aside first, as a balance of their own (`Holder::Aside`), and spent once everybody
has read the line. Nothing is worked out from receipts.

| The server stops | Afterwards |
|---|---|
| Before the price is stored | Nothing was paid |
| While the line waits | The gems come back at the next start, once |
| After the line was read | They are spent, and no start gives them back |
| In the moment between reading and spending | The gems come back, although the line was read |

## Different from Wureta

Wureta sends at once and never gives anything back.
