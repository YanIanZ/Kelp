# Requests to the Nemo maintainer

From the Kelp side, 2026-12-30, after reading `Nemo-delivery` c976c2e. Nothing was changed
in Nemo.

## What Kelp does now

Version 1 of the control protocol is unchanged. New is what a logout, operation 5, means:

| Situation | Answer |
|---|---|
| Token of the newest browser login, also **after its 15 minutes** | `1`, and the game session ends |
| Token of an earlier login, or one that was exchanged or used for a logout | `0`. Newer sessions are not touched |
| Accepted, but the game did not confirm in time | The connection closes **without a byte** |

Operation 6 exchanges a remembered login, `K1.` in the client's saved password, for a
browser token. It works once, for the right name, and not after a ban or a logout. It
answers `0` unless Kelp runs with `KELP_QA_NATIVE_RESUME=1`.

## Needed

1. **Keep the session cookie longer than 900 seconds.** `session_cookie` in `main.rs` sets
   `Max-Age=900`. The browser drops it while the game goes on, so a later logout has no
   token. For example a day. Kelp still refuses old tokens for a new ticket.
2. **Keep the cookie if a logout is not confirmed.** `/player/logout` and the dashboard
   clear it on every result. After a closed connection, status 503, the player should be
   able to try again. Clear it after `1` and `0`.
3. Settle the 429 in `tests/kelp_qa.py`, which stops the paired test of `Nemo-delivery`.

## Checked together

| Test | Result |
|---|---|
| `Nemo-delivery` `tests/native_logout.py` with the feature `qa-native-refresh` | Passed |
| `Nemo` 434f8aa `tests/kelp_qa.py`, protocols 228 and 230 with observers | Passed |
| The same with `--handoff`, which now uses the token of the live build | Passed |
| `Nemo-delivery` `tests/kelp_qa.py` | 429, as before |

If Nemo is down, players in the game go on and only new logins fail. If Kelp is slow, a
login that nobody waits for any more is not carried out.
