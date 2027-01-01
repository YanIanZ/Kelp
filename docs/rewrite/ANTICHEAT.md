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

## The observe guard on the live listener

`src/security/mod.rs` holds `Guard`. Since `083786d` the listener has one in `Hub`, created
with `Guard::new(Mode::Observe, 6.0, 40, 100)` (`src/listener/hub.rs`). It only records:

| Finding | Rule | Live caller |
|---|---|---|
| An edit the ledger refused for rights | `TileRights` | `src/listener/tools.rs`, where `denied_edits` is counted. Worth nothing: stock clients let players punch what belongs to others |
| A tile action out of the building reach | `Reach` | `src/listener/tools.rs` on `Used::Unreached`, not `check_tile_action` (its range differs from `within_reach`, so honest players would be flagged) |
| An answer to a dialog that was not offered | `DialogForgery` | `src/listener/cards.rs`, every `Err` of `respond` goes through `check_dialog` |

No mode is `Enforce`: nothing new is kicked, banned or refused, and the answer to the player is
unchanged. When the score of an account passes 60, one line goes to stderr per account per ten
minutes, as JSON with the account number and no name or message text:
`qa watch {"account":ID,"score":N,"rule":"Reach"}` (`watch_line` in `src/security/mod.rs`).

Proof: `listener::tests::tapping_forbidden_tiles_thirty_times_is_recorded_and_still_playable`
(30 far taps are recorded, none enforced, the same player still acts next door),
`listener::tests::honest_building_two_hundred_blocks_keeps_the_score_at_zero`,
`tests/anticheat.rs::a_watch_line_is_json_with_a_number_and_no_name`, and `world_qa anticheat`
(the cheat has a watch line, the two honest players have none).

Still open: `check_tile_action` (frequency across kinds) has no live caller.

## What is not proven

Nothing in this file was seen in a stock client, and the numbers of the leash were not measured
against real network conditions. `world_qa anticheat` uses the local test client only.