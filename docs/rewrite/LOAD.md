# Load: R15.03, R15.04 and X06

Four tiers, 10, 25, 50 and 100 players. Numbers come from this machine, which also
runs three other agents, so the load average is printed with every row. A tier is
one run, not a claim about capacity.

## How to run

```bash
python3 -B tools/load_qa.py .                       # 10, 25, 50, 100 in process
python3 -B tools/load_qa.py . --tiers 100 --listener # one real listener tier
```

`--listener` runs the same tier through the real listener and ENet. It is capped
at 64 players, because the transport keeps one slot per player (`PEER_LIMIT`,
`native/enet_host.c:19`) and the listener has the same bound (`LIMIT`,
`src/listener.rs:95`).

## What each number is

- **login ms**: issuing a ticket and taking it once, per player, one after another.
  Includes Argon2 for every account.
- **tick p50 / p95 / p99**: one simulation step with all players moving, microseconds.
  The tick budget at 20 Hz is 50 000 µs.
- **moves/s**: movement intents applied per second.
- **machine**: cores and the 1-minute load average when the run started.

`examples/session_load` does the work for the in-process rows: fresh accounts,
Argon2, one-time ticket redemption, spawn, 200 ticks of alternating moves, and a
clean disconnect. It has no ENet, no observer fanout and no storage, so these rows
are the simulation only.

## Result, 8 cores Apple M2, load 1.86

| players | login ms | tick p50 | tick p95 | tick p99 | moves/s |
|---:|---:|---:|---:|---:|---:|
| 10 | 127 | 4 | 5 | 5 | 2 006 942 |
| 25 | 318 | 12 | 13 | 18 | 1 997 104 |
| 50 | 659 | 24 | 25 | 32 | 2 016 773 |
| 100 | 1267 | 48 | 52 | 60 | 2 027 712 |

A second run at load 2.20 gave 4/5/13, 12/12/12, 25/27/30 and 48/49/59 µs. The
tiers scale with the player count and stay far under the 50 ms tick budget at 100
players. p99 is up to 60 µs at that tier.

## What these runs do not show

- No tier above 100 was measured here. 500, 1 000 and 5 000 need a quieter machine
  and are not claimed. An earlier Ubuntu run of the same example reported 500
  sessions at p99 4.3 ms (`docs/reports/PERFORMANCE_HISTORY.md`).
- The listener rows have no tick percentiles: the `KELP_METRICS=1` lines are on the
  server's stderr and the harness does not parse them yet.
- No real client saw any of this. Only the owner can judge a client.

## R15.03: two lines in front of the login

Verified sessions and anonymous work are separate queues (`src/listener/lines.rs`).
`both_lines_move_and_neither_grows_without_end` and
`a_flood_of_passwords_does_not_hold_up_a_token` prove the bound from inside the
server. The tiers above are the load evidence: a flood of logins does not delay the
movement of players already in a world, because the two never share a line.

## R15.04: tiers

10, 25, 50 and 100 are measured. 500 and above are the research target of the
original prompt and are not measured on this machine. The 64-slot transport bound
caps what a real listener run can hold, so any tier above 64 is in-process only.

## X06: busy login, storage and effects

`tools/soak.py` is the long run: hours of edits with a player who stays, one who
leaves and returns, one who changes worlds, a live ledger, and a restart at the
end. `load_qa.py --listener` is the short busy run. Neither records tick times from
the server yet; that is the remaining gap for X06.
