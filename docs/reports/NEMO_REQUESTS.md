# Contract with Nemo about logins

From the Kelp side, 2026-12-30. Nothing was changed in Nemo. `Nemo-delivery` c976c2e does
not do all of this yet. Its maintainer has work in progress that does.

## Kelp

Version 1 of the control protocol is unchanged.

| Request | Answer |
|---|---|
| Logout (5) with the token of the newest browser login, also **after its 15 minutes** | `1`, and the game session has ended |
| Logout with the token of an earlier login, or one that was exchanged or used for a logout | `0`. Newer sessions are not touched |
| Logout that was accepted, but not confirmed in time | The connection closes **without a byte** |
| Refresh (4) with a token older than 15 minutes | `0` |
| Remembered login (6), `K1.` in the saved password | A browser token, once, for the right name, and not after a ban or logout. `0` without `KELP_QA_NATIVE_RESUME=1` |
| Any login | A ticket that has to be used **within two minutes** |

## Nemo

1. Keep what a logout needs longer than the 900 seconds of the session cookie, for example
   a day, and use it for a logout only. The game goes on after the cookie has ended.
2. `1` and `0` are final. Forget it then.
3. Without a byte or in a timeout nothing is known. Keep it, report an error, allow another
   attempt.
4. Replace it at every login, refresh and remembered login.
5. The address of the game that Nemo gives to clients must be the one in `KELP_LISTEN`.

## Acceptance

| # | Do | Expect |
|---|---|---|
| N1 | Log in, play 16 minutes, log out in the browser | The game ends |
| N2 | Log in in browser A, then in B, play with B, log out in A | B plays on |
| N3 | Stop Kelp, log out, start Kelp, log out again | First an error, then success |
| N4 | Log out twice | The second time nothing happens and nothing fails |
| N5 | Refresh after 16 minutes | Login form |
| N6 | `tests/kelp_qa.py` of `Nemo-delivery` | Passes. It stops with 429 at the moment |

`tools/nemo_accept_qa.py KELP TRANSPORT NEMO --late` runs N1 to N5 with real HTTPS and UDP
and waits the 16 minutes. If Nemo is down, players in the game go on.

## Checked together

| Test | Result |
|---|---|
| `Nemo-delivery` c976c2e, `tests/native_logout.py` with `qa-native-refresh` | Passed |
| `Nemo` 434f8aa, `tests/kelp_qa.py` with protocols 228 and 230, and with `--handoff` | Passed |
| Unfinished work on `Nemo-delivery` after c976c2e, a copy from 30 December, 02:50 | N1 to N5 passed |
| `Nemo` 8c57d61 (0.2.0-alpha), committed | N1 to N5 passed. Other runs stopped because of a [fault in the test](../engineering/SESSION_HANDOFF.md#solved-sessions-of-idle-players-that-ended) |
| `Nemo` 8c7e7a0 (0.9.0-beta), with real WebKit | No login was possible, see below |
| The same with the change below | WebKit, N2 to N4, lifecycle, logout, contract, protocol 230 with handoff, observers and remembered login passed. Committed as 071e2e8, N1 to N5 passed four times |

## Logins from the WebView were refused

Fixed in 071e2e8, points 2 and 3 are open. Since 8c57d61 `html()` in `src/main.rs` sends `Referrer-Policy: no-referrer`. A browser then
sends `Origin: null` with the login form, and Nemo refuses that with an empty 403. The
stock client on macOS showed an empty page after "Create account". Scripted logins do not
notice it, because they set the header themselves.

1. Send `same-origin` instead of `no-referrer`.
2. Run `tests/kelp_qa.py KELP_TARGET --webkit` before a release. It fails without the change.
3. A refused login should show the form with a reason. The client reports the JSON answer
   as "fail to get validation response".
