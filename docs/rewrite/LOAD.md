# Load: R15.03, R15.04 and X06

Four tiers, 10, 25, 50 and 100 players, each keeping every session moving for a minute.
Numbers come from this machine, which also runs three other agents, so the load average
is printed with every row. A tier is one run, not a claim about capacity.

## How to run

```bash
python3 -B tools/load_qa.py .                                  # 10, 25, 50, 100 in process, 60 s each
python3 -B tools/load_qa.py . --seconds 60 --listener          # plus a real listener row per tier
python3 -B tools/load_qa.py . --tiers 100 --seconds 300        # one tier for longer
```

`--seconds` is how long each tier keeps its players moving; 60 by default, which is the
duration the original prompt asks for. The in-process row paces its steps to the tick
rate so that the tier really lasts that long, and prints how much of it was spent
sleeping (`slept_ms`) so a run that fell behind the clock is visible.

`--listener` runs the same tier through the real listener and ENet. It is capped at 64
players, because the transport keeps one slot per player (`PEER_LIMIT`,
`native/enet_host.c:19`) and the listener has the same bound (`LIMIT`,
`src/listener.rs:95`).

## What each number is

- **seconds**: how long the tier kept its players moving.
- **login ms**: issuing a ticket and taking it once, per player, one after another.
  Includes Argon2 for every account.
- **tick p50 / p95 / p99**: one simulation step with all players moving, microseconds.
  The tick budget at 20 Hz is 50 000 µs. The in-process rows measure the step itself;
  the listener rows come from the server's own `qa metrics` line, which reports the
  step histogram it keeps with `KELP_METRICS=1`.
- **moves/s**: movement intents applied per second while the tier moved.
- **machine**: cores and the 1-minute load average when the run started.

`examples/session_load` does the work for the in-process rows: fresh accounts, Argon2,
one-time ticket redemption, spawn, one minute of alternating moves at the tick rate, and
a clean disconnect. It has no ENet, no observer fanout and no storage, so these rows are
the simulation only.

## Result, 8 cores Apple M2, load 2.9 to 3.8

| players | path | seconds | login ms | tick p50 | tick p95 | tick p99 | moves/s |
|---:|---|---:|---:|---:|---:|---:|---:|
| 10 | in-process | 60 | 143 | 72 | 102 | 140 | 200 |
| 25 | in-process | 60 | 321 | 130 | 158 | 194 | 500 |
| 50 | in-process | 60 | 639 | 243 | 291 | 330 | 1000 |
| 100 | in-process | 60 | 1261 | 82 | 506 | 548 | 2000 |
| 10 | listener | 60 | 1277 | 19 | 39 | 47 | 92 |
| 25 | listener | 60 | 3948 | 19 | 31 | 39 | 227 |
| 50 | listener | 60 | 7884 | 19 | 31 | 39 | 442 |

In process, 100 players stay under two percent of the 50 ms that a tick may take.

**The two paths cannot be compared.** A listener handles movement in an event, when the packet
arrives, so its tick holds only what is left for a step and looks the same for 10 and 50 players.
What grows with players there are the events. Measured again on 2027-01-01 in Kelp-next, 15 s each,
load 3.3 to 4.1:

| players | event p50 | event p99 | moves/s |
|---:|---:|---:|---:|
| 10 | 27 | 111 | 89 |
| 25 | 23 | 159 | 211 |
| 50 | 19 | 191 | 384 |

An event has at most one packet of one player, and now and then a step that was due. The tool
refuses a listener run that did not last as long as it should, such as with a client that was built
before this tool: run `bash tools/build_transport.sh target/enet` first. Login time grows with the
tier because Argon2 runs once per account, one after another.

## What these runs do not show

- The listener path holds at most 64 slots, so the 100-player tier has no listener row.
  Any tier above 64 is in-process only.
- Tiers above 100 (500, 1 000, 5 000) were not measured on this machine. 500, 1 000 and
  5 000 need a quieter machine and are not claimed. An earlier Ubuntu run of the same
  example reported 500 sessions at p99 4.3 ms (`docs/reports/PERFORMANCE_HISTORY.md`).
- The listener rows report the server's own tick histogram, not a client-side render or
  audio measurement; X06 asks for those too and they are not recorded here.
- No real client saw any of this. Only the owner can judge a client.

## R15.03: two lines in front of the login

Verified sessions and anonymous work are separate queues (`src/listener/lines.rs`).
`both_lines_move_and_neither_grows_without_end` and
`a_flood_of_passwords_does_not_hold_up_a_token` prove the bound from inside the
server. The tiers above are the load evidence: a flood of logins does not delay the
movement of players already in a world, because the two never share a line.

## R15.04: tiers

10, 25, 50 and 100 are measured, each for a minute. 500 and above are the research target
of the original prompt and are not measured on this machine. The 64-slot transport bound
caps what a real listener run can hold, so any tier above 64 is in-process only.

## X06: busy login, storage and effects

`tools/soak.py` is the long run: hours of edits with a player who stays, one who
leaves and returns, one who changes worlds, a live ledger, and a restart at the
end. `load_qa.py --listener` is the short busy run, and its rows now carry the server's
own tick percentiles. The remaining gap is the client-side measurements X06 asks for
(render delay, audio drop, bandwidth): the harness records none of them.
