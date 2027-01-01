# Codes and the community address

R01.04, written on 2026-12-31. State: verified by programs, not seen in a stock client.

| Setting | Meaning |
|---|---|
| `KELP_CODES` | A file with mode 600. Each line has a code and its gems: `SPRING-2026-ABCD 25`. `#` begins a comment |
| `KELP_COMMUNITY_URL` | An address with https that players read when they enter a world |

Without them the menu has neither. The file is read when the server starts.

- **One code is one payment to one account**, 1 to 10,000 gems. `/redeem CODE`, or the page in the
  menu. For ten players make ten codes.
- A code has 12 to 40 letters and digits. Capital letters and dashes make no difference. Make them at
  random, for example with `openssl rand -hex 8`.
- The payment has the SHA-256 of the code as its key, so it cannot happen twice, also after a crash
  or a restore. A code whose line is removed and added again stays used.
- A restore goes back to the backup. Codes used after it can be used again, and their gems are gone
  as well.
- Neither the log nor the database has a code. A mistake in the file is told with its line number.
- A wrong code and one that somebody else has used get the same answer. There are five tries, then
  one more every minute.
