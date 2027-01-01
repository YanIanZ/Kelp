# Announcements

Part of W01. `/announce TEXT` says something to every world, for gems. It needs `KELP_QA_SOCIAL`.

| | |
|---|---|
| Price | `PRICE` gems, fixed for every length |
| Audience | Every connected player, whoever is in a world or not |
| Preview | `/announce preview TEXT` shows the line and the price, and costs nothing |
| Cancel | `/announce cancel` within `LIFE` ms, and gives the price back once |
| Limits | 1 every `COOLDOWN` ms, and `MOST` live at a time |
| Mute | A muted player cannot announce, and cannot cancel |
| Ignore | Whoever ignores the sender does not hear the line, and is not told |
| Age | A line that was not cancelled is shown for `LIFE` ms and then gone |

## Rules

- The price leaves the purse in one ledger entry, with its receipt. The line is stored after
  that and only names the entry, so a crash between the two writings cannot lose the price or
  the line.
- Repeating the same request pays once. The key names the announcement and the text of it, so
  two different lines never share a payment.
- A cancel gives the gems back once, out of the entry that stored the line. It does not need
  the line to be found in the list.
- A player who is muted or ignored sees the same as everyone else, and the sender learns
  nothing about who did not hear.

## How the price stays safe

| The server stops | Afterwards |
|---|---|
| Before the price is stored | The purse is as it was. There is no line |
| Between the price and the line | The purse is gone and the list shows the line |
| Before the cancel is stored | The cancel is asked again and pays back once |

## Different from Wureta

Wureta has one broadcast command for operators. Kelp charges players for it and lets them
take it back while it is still live.
