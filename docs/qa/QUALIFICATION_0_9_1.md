# Qualification package for 0.9.1

Everything that needs a person, a stock client or another machine, in the order in which
it saves the most time. **Do not start before 0.9.0 is declared.** Use disposable accounts.

## 1. Preparation, 15 minutes

1. Note the commit, the client version and the date. Copy the data directory.
2. Build the server and the helper from the same commit.
3. Follow the setup in the [client checklist](MANUAL_CLIENT_CHECKLIST.md#setup).

## 2. First session, one player

| Part | Checklist |
|---|---|
| Login, menu, entering a world | D |
| Landscape and standing on it | B |
| Store, digging, placing | C1 to C7 |
| Dialogs | A |

Then walk, jump, fall from a height and use a door for five minutes. Stop Kelp and note
`across`, `up` and `down`. They decide about a limit on speed.

## 3. Second session, two players

| # | Do | Expect |
|---|---|---|
| P1 | The second player digs in the first one's world | Refused with a line. The block stays on both screens |
| P2 | `/world role NAME builder`, dig, `/world remove NAME`, dig | Works, then refused at once |
| P3 | Both dig in KELP | Works for both, both see it |
| P4 | Both move and jump | No jumping back, right place on the other screen |

Rows F1 to F4 of the checklist cover the look of the lines and panels.

## 4. Login and logout

| # | Do | Expect |
|---|---|---|
| L1 | Quit and start the client within 15 minutes | World menu without a password |
| L2 | Play for 20 minutes | No disconnect |
| L3 | Log out in the client after 20 minutes | The game session ends. Needs the [change in Nemo](../reports/NEMO_REQUESTS.md) |
| L4 | Log in on a second computer, then log out on the first | The second one plays on |
| L5 | `/tempban NAME 5m test` as operator | Disconnected, login refused, works again after five minutes |

## 5. Failures

| # | Do | Expect |
|---|---|---|
| R1 | Dig, then `kill -9` the server and start it | Everything confirmed is there. No file has to be removed |
| R2 | Dig, then `kill -TERM` the server | Clean end, everything is there |
| R3 | Stop Nemo while playing | Play goes on, new logins fail |

## 6. On the server that will be used

| # | Do | Expect |
|---|---|---|
| S1 | `python3 tools/check_sandbox.py` as the user of Kelp. CI does it elsewhere | Passes |
| S2 | `python3 tools/crash_qa.py SERVER TRANSPORT` | Passes |
| S3 | `python3 tools/soak.py SERVER TRANSPORT 480` with nothing else running | No error, memory levels off, the log is compacted, `over_50_ms` is 0. If not, compare `step_us` and `commit_us` of that minute |
| S4 | A stock client of an invited player through WireGuard, see [deployment](../../DEPLOYMENT.md#network) | Login, menu, world, movement |
| S5 | The same client without the tunnel | No connection |
| S6 | Restore a backup into an empty directory and start | Same worlds and balances |

## 7. By somebody else

An independent review of `admission`, `listener::browsers`, `listener::ledger`,
`listener::door`, `listener::exposure`, `native/enet_host.c` and `native/sandbox.h`, and of the
[transport design](../engineering/TRANSPORT_SECURITY.md).

## Verdict

Every row passes or has a decision by the owner. Load with many players is measured
separately. Nothing here shows how many players a server can hold.
