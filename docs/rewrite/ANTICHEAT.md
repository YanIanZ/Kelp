# Anticheat: reach, rate and old pages

QA item 3 of KELP-04, written on 1 Jan 2027. State: verified by programs and by the local test
client, not seen in a stock client.

Three kinds of cheat are checked here, and each has a rule of its own in the code:

| Cheat | Rule | Where | Proof |
|---|---|---|---|
| Editing or punching a tile that is too far | 4 tiles from the middle of the body, more with the `far` ability of worn clothes | `src/building.rs` `reaches`, called by `src/listener/tools.rs` before any edit | `tests/anticheat.rs a_punch_reaches_no_further_than_the_body_allows`, `world_qa anticheat` |
| Acting faster than a player acts | one tool packet per `tick_rate_hz / 6` ticks per slot, and one authoritative move per simulation step | `src/listener/tools.rs` `tool_after`, `src/motion.rs` `apply` | `a_player_never_edits_far_away_or_faster_than_its_leash` |
| Running further than a player can | 20 tiles a second, saving up to 8 tiles of debt, never a teleport | `src/listener.rs` `Leash` | `a_leash_forgives_delays_but_no_teleports`, `nobody_is_faster_than_a_tile_per_step_however_much_is_sent`, `world_qa anticheat` |
| Answering a page that is gone | a dialog answers only with the token of the page open now | `src/dialogs/session.rs` `respond` | `tests/dialogs.rs`, `world_qa anticheat` |

## What an honest player is never punished for

- **Latency.** The leash saves distance while a packet is missing, so a player who stutters for
  half a second is put back where they are, not frozen. A long silence saves no more than a short
  one, so a teleport is still refused.
- **Two edits in one step.** The second is dropped, not queued. Nothing is lost, the client keeps
  its own view until the next one.
- **Late visitors and players without rights.** They get their own refusal, and the refusal of one
  is not counted against another.

## Where the policy layer still is

`src/security/mod.rs` holds `Guard`: `check_tile_action` (frequency, world access, reach),
`check_dialog` (forgery) and an evidence ring of 4096 entries, with `Mode::Observe` to measure
false positives before enforcing. It is proven by `tests/anticheat.rs`, and it is reached from
`src/devtools/simulation.rs` only. **It is not connected to the live listener.** The checks the
listener does make are the ones above, which are per packet, not a rate per player across kinds,
and they leave no record of who keeps trying. Connecting `Guard` is the next step and is not done.

## What is not proven

Nothing in this file was seen in a stock client, and the numbers of the leash were not measured
against real network conditions. `world_qa anticheat` uses the local test client only.