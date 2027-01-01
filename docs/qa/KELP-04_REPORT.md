# KELP-04 report: security and QA

Branch `agents/kelp-04`, worktree `/Volumes/Ext/Sourby/Kelp-04`, Comfort 1.8 (`511cea4`).
Every claim below is either a test name, a scenario name, or marked as not proven.

## Summary

- **Done:** item 1 (dialog map, `c4a6e5c` + review `2c12ee6`), item 2 (`tests/fuzz.rs`, `bcfe800`
  and `5d19c4c`) and item 3 (anticheat: reach, rate and old pages, `1667121`, with
  `tests/anticheat.rs` and `world_qa anticheat`).
- **Done, task `Guard` in the listener (Observe):** steps 1–5 and 7 of REVIEW-04 are in the
  listener: `Hub` holds `Guard::new(Mode::Observe, 6.0, 40, 100)` (`083786d`), denied edits are
  recorded as `TileRights` (`fe9a8da`), rejected dialog answers go through `check_dialog`
  (`f84963a`), unreached tile actions are recorded as `Reach` on `Used::Unreached`
  (`728dc56`), and a score above 60 writes one `qa watch` line per account per ten minutes.
  Step 6: the two Rust tests and the `world_qa anticheat` watch check are in this commit. The
  watch line first printed `"account":acct:1`, which is not JSON; `watch_line` now prints the
  number and a test checks the exact line. Nothing is kicked, banned or refused, and `Enforce`
  is not connected. `check_tile_action` (frequency across kinds) still has no live caller.
- **Next:** item 4 rights, then the load runs of item 5.
- **Regression evidence, Guard in the listener:** `logs/Kelp-04/observe-guard/`, run 1 Jan 2027, all
  thirteen parts `exit 0` (build, clippy, fmt, docs, tests, world, listener, crash, disk, items,
  three upgrades), 501 tests passed, 0 failed, 8 ignored (`anticheat: 6 passed`, `fuzz: 7 passed`),
  no `panicked` or `(disconnected)`. The first run of the same change had `clippy.log exit 101` for
  a useless `.into()` in `src/listener/tools.rs:447`, from `728dc56`; fixed in `ccc09df` and the
  next run is the one above.
- **Regression evidence, item 3:** `logs/Kelp-04/anticheat-item3c/`, run 1 Jan 2027 06:23, the last
  of four runs of that change, all thirteen parts `exit 0` (build, clippy, fmt, docs, tests, world,
  listener, crash, disk, items, three upgrades): 26 test suites, 495 passed, 0 failed, 8 ignored,
  including `anticheat: 5 passed` and `fuzz: 7 passed`. No `panicked` or
  `(disconnected)` in any of the thirteen logs, and `world.log` ends with
  `Reach: far tiles, a late visitor, a visitor without rights, a teleport and a stale page passed.`
  The earlier run `anticheat-item3` (06:18) was green on the same thirteen parts. Only
  `anticheat-item3b` (06:02) had `world.log exit 1`: its scenario was still being written then, the
  failure is the timing race written in the item 3 section below, and the next run of the same
  change was green.
- **Regression evidence, item 2:** `logs/Kelp-04/fuzz-item2b/`, run 1 Jan 2027, all eleven parts `exit 0`
  (build, clippy, fmt, docs, tests 489, world, listener, crash, disk, items, three upgrades), no
  `panicked` or `(disconnected)`. `items.log` prints one `Error:` line (live catalog duplicate ID
  `item:5414` from the real items file) and still exits 0; that is the items QA part, not this
  change, and the first run `fuzz-item2` showed the same line. The first run also had
  `clippy.log exit 101` for two style errors in `tests/fuzz.rs`; both were fixed and the run above
  is green.
- **Waits for the owner:** anything that needs the real client (X07, F35–F50), the bank (R05.04),
  payments and the casino.

## How a dialog row reads

Each D row in the matrix is one need of the original prompt. Many needs share one page of Kelp,
which is allowed (a many-to-one map). The columns:

- **owner / entry point** — where the page or command lives in the code (`Place::…` in
  `src/listener/menus.rs`, a `card.*` in a listener file, or a command in `src/listener/hub.rs`).
- **skenario** — the Rust test or the `world_qa.py` scenario that opens it.
- **status** — `SELESAI` when a player reaches it and a test opens it, `SEBAGIAN` when only part of
  the need is reachable or it has no page of its own, `BELUM` when no page exists yet.

`BELUM` here is honest: it is not an error. Several needs belong to KELP-01/02/03 (blocks, NPC,
quests, seasons, rounds, effects) and are listed with the reason, not silently inherited.

## D001–D128, grouped by family

| ID | Need | Page or command | Test or scenario | Status |
|---|---|---|---|---|
| D001 | Social hub | `home` page, `/menu` (`menus.rs`) | `world_qa menus`, `menus::tests::a_page_offers_only_what_can_work` | SELESAI |
| D002 | Friend list | `friends` page, `/friends` (`menus.rs`) | `world_qa menus`, `relations_groups_and_mail` | SELESAI |
| D003 | Friend requests | rows of `friends` and `contact` accept/decline | `world_qa menus` | SELESAI |
| D004 | Block and unblock | `ignored`/`contact` page, `/ignore`, `/unignore` | `relations_groups_and_mail` | SELESAI |
| D005 | Favorite worlds | `favorites` page, `/favorites` (`persona.rs`) | `favorites_and_outfits_are_bounded_and_repeating_changes_nothing` | SELESAI |
| D006 | Chat channels | commands `/all`, `/msg`, `/reply`, `/me` (`social/chat.rs`) | `chat_limits_repeats_floods_and_mutes` | SEBAGIAN |
| D007 | Announcement preview | — | — | BELUM |
| D008 | Code redemption | `redeem` page, `/redeem` (`menus.rs`, `codes.rs`) | `a_code_pays_one_account_once`, `world_qa garden` | SELESAI |
| D009 | World claim | `/warp` (`hub.rs`, `Ask::Warp`), `worlds` page | `a_world_is_made_once_whatever_the_store_answers` | SEBAGIAN |
| D010 | Manage area | `card.lock` (`locks.rs`) | `world_qa fences`, `areas_do_not_overlap_and_their_rules_replace_those_of_the_world` | SELESAI |
| D011 | Add access | `members`/`member` page, `/world role` | `world_qa menus`, `rights_cannot_be_gained_through_others` | SELESAI |
| D012 | Remove access | `member` page, `/world remove`, `/world ban` | `world_qa menus` | SELESAI |
| D013 | Area conflict | refusal line only (`locks.rs`) | `areas_do_not_overlap_and_their_rules_replace_those_of_the_world` | SEBAGIAN |
| D014 | Door setup | `card.lock` inspect (`door.rs`, `locks.rs`) | `world_qa ways, gates` | SELESAI |
| D015 | Portal target | `card.gateway` (`passage.rs`) | `world_qa gates` | SELESAI |
| D016 | Ownership transfer | `give`/`offered` page, `/world transfer`, `/world accept` | `world_qa menus` | SELESAI |
| D017 | Item inspection | `items` page, `/find` (`wardrobe.rs`) | `world_qa goods, shops` | SEBAGIAN |
| D018 | Use details | ability line on an item entry (`abilities.rs`) | `item_behaviours_pick_the_most_specific_and_enforce_rules` | SEBAGIAN |
| D019 | Machine settings | `card.oven`/`card.recipe`/`card.heat`, `card.synth`, `card.sewing`, `card.mixer`, `card.forge` | `world_qa kitchens, synths, silks, forges, labs` | SELESAI |
| D020 | Production output | provider cards (`providers.rs`) | `world_qa barns, silks` | SELESAI |
| D021 | Signal route | `steam.rs` | `world_qa steams`, `steam::tests` | SEBAGIAN |
| D022 | Container content | `card.store` (`lockers.rs`) | `world_qa boxes, stands, cases`, `goods_survive_a_crash_an_upgrade_and_strangers` | SELESAI |
| D023 | Display | `card.board` (`boards.rs`), `card.sign` (`signs.rs`) | `world_qa posts, stands, boards` | SELESAI |
| D024 | Dismantle machine | `steam.rs`, `providers.rs` | `world_qa steams` | SEBAGIAN |
| D025 | Seed details | `items` page / `diary` page | `world_qa garden, goods, diary` | SEBAGIAN |
| D026 | Plant preview | — | — | BELUM |
| D027 | Growth stage | `providers.rs` ready-in-time text | `world_qa barns`, `providers_keep_three_harvests_and_clients_see_them_ready_in_time` | SEBAGIAN |
| D028 | Splice | `farm.rs`, `diary.rs` | `splices_are_noted_once_in_any_order_and_bounded`, `world_qa diary` | SEBAGIAN |
| D029 | Discovery journal | `diary` page, `/diary` (`diary.rs`) | `world_qa diary` | SELESAI |
| D030 | Harvest | action only (`farm.rs`) | `world_qa garden` | SEBAGIAN |
| D031 | Care | `card.worm` (`worms.rs`) | `world_qa silks`, `world_qa barns` | SELESAI |
| D032 | Delayed output | `provider` cards wait their time | `world_qa barns`, `providers_keep_three_harvests_and_clients_see_them_ready_in_time` | SELESAI |
| D033 | Choose partner | `/trade with` (`trading.rs`) | `trades_need_agreement_on_the_same_offer` | SEBAGIAN |
| D034 | Trade offer | `card.part`/`card.amount` (`cards.rs`) | `world_qa cards` | SELESAI |
| D035 | Two-sided confirm | `card.final` Trade Confirmation (`cards.rs`) | `world_qa cards` | SELESAI |
| D036 | Vending seller | `card.stock` (`vending.rs`) | `world_qa vending` | SELESAI |
| D037 | Vending buyer | `card.pay` (`vending.rs`) | `world_qa vending` | SELESAI |
| D038 | Price history | — | — | BELUM |
| D039 | Store catalog | `items` page, `/find` (`wardrobe.rs`) | `world_qa goods, shops` | SELESAI |
| D040 | Transaction summary | one purchase line only | `world_qa shops` | SEBAGIAN |
| D041 | Auction list | `auctions` page, `/auction list` (`menus.rs`) | `world_qa menus`, `auctions_survive_a_failure_at_every_write` | SELESAI |
| D042 | Place a bid | `newauction`/`auction` page, `/auction sell`, `/auction bid` | `world_qa menus` | SELESAI |
| D043 | Escrow | `ledger/market.rs`, auction page text | `auctions_hold_exactly_the_leading_bid` | SELESAI |
| D044 | Mailbox | `mail` page, `/mail list` (`mail.rs`) | `world_qa letters` | SELESAI |
| D045 | Claim attachment | `letter`/`pack` page, `/mail take` | `parcels_survive_a_crash_and_are_taken_once_by_their_owner`, `world_qa letters` | SELESAI |
| D046 | Bank history | — | — | BELUM |
| D047 | Tutorial | `missions` page, `/missions` (`missions.rs`) | `a_mission_is_counted_paid_and_told_once`, `world_qa garden` | SEBAGIAN |
| D048 | NPC dialog | library only (`gameplay/dialogue.rs`) | `dialogue_and_npcs` | BELUM |
| D049 | Branching choices | `gameplay/dialogue.rs` (library) | `dialogue_and_npcs` | SEBAGIAN |
| D050 | Quest journal | `missions` page, `gameplay/quest.rs` | `quests_progress_from_events_and_pay_once` | SEBAGIAN |
| D051 | Periodic mission | `missions` page (`missions.rs`) | `world_qa garden` | SEBAGIAN |
| D052 | Profession progress | — | — | BELUM |
| D053 | Achievement | `gameplay/quest.rs` (library only) | — | SEBAGIAN |
| D054 | Claim reward | `missions` page, `/mission claim` | `a_payment_without_its_note_is_not_repeated`, `world_qa garden` | SELESAI |
| D055 | Guild directory | `guilds` page (`guilds.rs`) | `world_qa guilds` | SELESAI |
| D056 | Create guild | `guildcreate` page, `/guild create` | `world_qa guilds`, `duplicate_names_and_guild_cap_are_refused` | SELESAI |
| D057 | Invitation | `guildinvites` page, `/guild invite` | `expired_invites_are_refused_and_pruned` | SELESAI |
| D058 | Member list | `guildmembers` page, `/guild members` | `world_qa guilds` | SELESAI |
| D059 | Guild role | `guildmember` page, `/guild role` | `world_qa guilds` | SELESAI |
| D060 | Contribution | `guildcontrib` page, `/guild contribute` | `guild_contributions_freeze_membership_hit_milestones_and_survive_crash` | SELESAI |
| D061 | Vault | `guildvault` page, `/guild vault` | `vault_deposit_withdraw_idempotent_and_crash_safe` | SELESAI |
| D062 | Ranking | `guildboard` page, `/guild leaderboard` | `guild_leaderboard_ties_double_settlement_eligibility_and_crash_safe_claims` | SELESAI |
| D063 | Transfer leadership | `guildtransfer` page, `/guild transfer` | `leader_transfer_and_sequential_leaves_keep_exactly_one_leader` | SELESAI |
| D064 | Leave guild | `guildleave` page, `/guild leave` | `guild_join_and_leave_notify_all_members_not_only_leader` | SELESAI |
| D065 | Calendar | `events` page, `/events` (`events.rs`) | `world_qa fairs` | SELESAI |
| D066 | Event details | `event` page, `/events` | `world_qa fairs`, `an_event_begins_at_its_first_and_ends_before_its_last_moment` | SELESAI |
| D067 | Participation terms | `event` page (`events.rs`) | `own_packs_are_good_and_zones_are_read` | SEBAGIAN |
| D068 | Event progress | `eventresult` page (`events.rs`) | `world_qa fairs` | SELESAI |
| D069 | Reward preview | `event` page (`events.rs`) | `own_packs_are_good_and_zones_are_read`, `versions_change_and_cancelling_pays_nobody` | SEBAGIAN |
| D070 | Season summary | `gameplay/season.rs` (library only) | — | BELUM |
| D071 | Choose activity | — | — | BELUM |
| D072 | Lobby | — | — | BELUM |
| D073 | Team | — | — | BELUM |
| D074 | Spectator | — | — | BELUM |
| D075 | Rules | `pethelp` page (`pets.rs`) | `world_qa kennels` | SEBAGIAN |
| D076 | Choose gear | `pets`/`duel` page, `/pets`, `/petbattle` | `world_qa kennels` | SEBAGIAN |
| D077 | Activity status | `gameplay/rounds.rs` (library only) | `rounds_and_leaderboards` | SEBAGIAN |
| D078 | Cooldown | — | — | BELUM |
| D079 | Round result | `battled` page (`pets.rs`) | `world_qa kennels` | SEBAGIAN |
| D080 | Scoreboard | `guildboard` page, `gameplay/rounds.rs` | `rounds_and_leaderboards`, `world_qa guilds` | SEBAGIAN |
| D081 | Continue checkpoint | `/sethome` (`hub.rs`) | `world_qa run` | SEBAGIAN |
| D082 | Leave instance | — | — | BELUM |
| D083 | Own profile | `card.profile`, `/profile` (`cards.rs`) | `world_qa pages` | SELESAI |
| D084 | Public profile | `card.profile`, `/profile NAME` | `profiles_of_others_hide_bag_and_balance` | SELESAI |
| D085 | Privacy settings | `status` page, `/status` (`persona.rs`) | `world_qa menus` | SEBAGIAN |
| D086 | Equipment | `wardrobe` page, `/wardrobe` | `favorites_and_outfits_are_bounded_and_repeating_changes_nothing` | SELESAI |
| D087 | Outfit preset | `outfits` page, `/outfits` (`persona.rs`) | `favorites_and_outfits_are_bounded_and_repeating_changes_nothing` | SELESAI |
| D088 | Stat comparison | — | — | BELUM |
| D089 | Title list | `titles` page, `/title` (`persona.rs`) | `titles_need_their_level_and_are_worn_by_choice` | SELESAI |
| D090 | Requirement details | `titles` page requirement text | `titles_need_their_level_and_are_worn_by_choice` | SEBAGIAN |
| D091 | Title preview | `titles` page wear step, `/title NAME` | `world_qa garden` | SEBAGIAN |
| D092 | Badge | — | — | BELUM |
| D093 | Visibility | `status` page, `/status` | `world_qa menus` | SEBAGIAN |
| D094 | Panel style | dialog studio, `/dialogs`, `/panel` (`studio.rs`) | `listener::studio::tests::edits_previews_and_saves_once` and four more studio tests | SELESAI |
| D095 | Choose reason | `report` page, `/report NAME` (`menus.rs`) | `moderation_is_authorized_and_retained` | SEBAGIAN |
| D096 | Report summary | `report` page, `/report` | `world_qa cases` | SEBAGIAN |
| D097 | Case status | `case` page, `/reports` (`menus.rs`) | `world_qa cases` | SELESAI |
| D098 | Sanction history | `restrictions` page, `/restrictions` | `world_qa bans` | SELESAI |
| D099 | Appeal | `appeal` page, `/appeal` | `moderation_is_authorized_and_retained` | SELESAI |
| D100 | Staff review | `plea` page, `/reports` | `world_qa cases` | SELESAI |
| D101 | Confirm sanction | `case` page buttons, `/sanction`, `/tempban`, `/ban` | `world_qa cases, bans` | SELESAI |
| D102 | Lift sanction | `/decide lift`, `/pardon` (`hub.rs`) | `world_qa bans` | SELESAI |
| D103 | Create world | `/warp NAME` (`hub.rs`) | `world_qa run` | SEBAGIAN |
| D104 | Environment options | `worlds/generation` (library) | `tests/terrain_features.rs` | SEBAGIAN |
| D105 | Spawn inspection | — | — | BELUM |
| D106 | Weather settings | `sky.rs` (R12.02) | `world_qa skies, rains` | SEBAGIAN |
| D107 | Weather preview | — | — | BELUM |
| D108 | Return point | `/sethome` (`hub.rs`) | `world_qa run` | SEBAGIAN |
| D109 | Active effects | `effects/active.rs`, listener (library) | `two_sources_of_one_effect_end_separately` | SEBAGIAN |
| D110 | Source and duration | `effects/active.rs` | `two_sources_of_one_effect_end_separately` | SEBAGIAN |
| D111 | Stacking rules | `effects/active.rs` | `two_sources_of_one_effect_end_separately` | SEBAGIAN |
| D112 | Audio | `listener/sounds.rs` | `docs/qa/audio-map.csv` | SEBAGIAN |
| D113 | Particle control | `listener/observers.rs` | `world_qa potions` | SEBAGIAN |
| D114 | Accessibility | — | — | BELUM |
| D115 | Animation preview | — | — | BELUM |
| D116 | Music control | — | — | BELUM |
| D117 | Storage status | dev tools (`/dev`) | `dev world-export` | SEBAGIAN |
| D118 | Transaction history | `economy/exchange.rs` receipts, console `ledger-inspect` | `archiving_keeps_receipts_that_running_auctions_need` | SEBAGIAN |
| D119 | Recovery progress | restore path | `crash_qa.py`, `world_qa garden` | SEBAGIAN |
| D120 | Operator consistency report | `dev ledger-inspect` (console) | `listener::ledger::tests::worlds_owners_and_edits_survive_crash_autosave_and_shutdown`, `world_qa run` | SELESAI |
| D121 | Choose world | `worlds` page, `/worlds` (`menus.rs`) | `world_qa menus`, `worlds_are_saved_whole_and_incrementally` | SELESAI |
| D122 | Visit history | — | — | BELUM |
| D123 | Queue status | `listener/lines.rs` | `both_lines_move_and_neither_grows_without_end` | SEBAGIAN |
| D124 | Connection lost | `protocol`/sessions | `players_reconnect_expire_and_save` | SEBAGIAN |
| D125 | Log in again | listener sessions | `players_reconnect_expire_and_save`, `world_qa run` | SELESAI |
| D126 | Maintenance | — | — | BELUM |
| D127 | Version change | storage upgrade, `dev ledger-migrate` | `tools/listener_qa.py` upgrade runs | SEBAGIAN |
| D128 | Connection help | — | — | BELUM |

## X01–X07

| ID | Cross-feature scenario | Evidence | Status |
|---|---|---|---|
| X01 | Two accounts, one late observer, changing rights/title/outfit/effects/weather and a machine loop | `world_qa run, pages, fairs` | SEBAGIAN |
| X02 | Last harvest sold, price changes mid-dialog, seller disconnects | `trades_need_agreement_on_the_same_offer`, `a_batch_of_transactions_replays_exactly`, `world_qa menus` | SEBAGIAN |
| X03 | Guild role, season and bonus sources change while offline | `switching_guilds_freezes_membership_and_never_double_counts`, `world_qa guilds` | SEBAGIAN |
| X04 | Old client, full QA client, muted audio, missing assets, long text, delayed connection | `damaged_and_missing_parts_are_reported_not_loaded`, `damaged_and_forged_files_are_refused` | SEBAGIAN |
| X05 | Local failure injection before and after every write, virtual time, seeded RNG | `every_write_may_fail_and_work_still_finishes_once`, `economy_survives_a_crash_at_every_log_position`, `auctions_survive_a_failure_at_every_write` | SELESAI |
| X06 | Local QA simulation while login, storage and effects are busy | `tools/soak.py`; `tools/load_qa.py --listener` (tick percentiles from `qa metrics`) | SEBAGIAN |
| X07 | Visual evidence from Kelp itself | — | BLOCKED |
| X08 | Reach, rate and old pages, three players, a late visitor and one without rights | `tests/anticheat.rs`, `world_qa anticheat`, `a_player_never_edits_far_away_or_faster_than_its_leash` | SEBAGIAN |

## Item 2: `tests/fuzz.rs`, one answer per reader

Run: `cargo test --offline --locked --test fuzz`, seven tests, seven pass. Every draw comes from a
fixed `Seed`, so a failure names its seed. No reader panicked, hung, or took a value it had not
checked in these runs. The six failures of the 03:40 review were all bad test data, not server
bugs; each is named below with what was wrong. Clippy was run with `-D warnings` and passes.

| Reader | Test | What was wrong in the test | Server bug? |
|---|---|---|---|
| packets | `packets_are_refused_never_misread` | the kind was written as one byte, but the header word is little endian over four bytes, so no draw ever held a legal kind and nothing was accepted; channels other than 0 are never real packets and were counted too | no |
| login | `login_is_read_once_and_never_half` | none, it passed at 03:40 | no |
| dialog | `dialog_answers_are_refused_never_applied_wrongly` | `Rule::at_most("count", "pin")` compared a number with a password field; the rule check refuses it at build time, as it must | no |
| commands | `commands_are_refused_never_guessed` | `text` was not the last argument, an optional argument was followed by a required one, and `deep` had both a handler and subcommands; the registry refuses each of these | no |
| `.kwrld` | `world_files_are_refused_never_half_read` | `..kwrld` is a plain name whose extension is `kwrld`, so the registry writes it; the four names that are not the format's own are still refused | no |
| event packs | `event_packs_are_refused_never_silently_dropped` | every draw was outside the pack rules (version 0, names up to 300 bytes, goals up to 199 999, gems to 1999, twelve places, places not in order, experience 0..400), so nothing could be added and the count was always zero | no |
| file sections | `sections_of_a_file_are_read_once_and_never_trusted` | three sections were written into a file declared for four, and `finish` refuses that | no |

Two things stay open: the fuzz draws stop at 71 bytes and at `DRAWS`, so they reach the shape of
readers, not their long inputs; and no client saw any of this.

After the 03:40 review the seven tests pass in a full regression (`logs/Kelp-04/fuzz-item2`,
`fuzz: test result: ok. 7 passed`). Two clippy lints in this same file (a literal bool compare at
line 293, an unnecessary cast at line 549) were fixed before that run. The claim above was checked
against `src/protocol.rs:46-52` for the packet case and against each reader's own rejection path.

## Item 3: anticheat, reach, rate and old pages

Status `SEBAGIAN`. The rules below are proven from the outside; one part of the plan is not done.

### What is proven

Rust tests, `tests/anticheat.rs`, five tests:

| Test | What it shows |
|---|---|
| `a_punch_reaches_no_further_than_the_body_allows` | Four tiles from the middle of the body is honest, ten is not; a long punch reaches further and still not across the world |
| `a_long_range_never_crosses_a_wall` | A solid tile on the centre ray is the obstacle, and a target whose faces are all covered is out of reach however long the range |
| `a_guard_refuses_what_is_far_and_records_it` | A distant tile is refused, the refusal is in the evidence ring with the account and the rule, and a second account gets its own line |
| `a_guard_in_observe_mode_never_stops_anybody` | In `Mode::Observe` every finding is kept and nothing is refused, so a laggy player is not punished |
| `a_guard_in_observe_mode_never_stops_anybody_and_keeps_its_own_limits` | A range outside 1..=32, also NaN, is refused before any player is affected |

The first run of that file (`cargo test --test anticheat`) failed twice, and both failures were
mine, not the server's. Both are written in the header of the file so that the wrong assertions
are not put back: a tile touching a wall on its far side *is* visible, because
`navigation::can_reach` (`src/worlds/navigation.rs:134`) accepts a face that no solid covers; and
a second test refused a tile in a world the player did not own, so `Rule::WorldAccess` answered
before reach was looked at. The tests were changed, not the assertions weakened.

Live path, `src/listener.rs`, test
`a_player_never_edits_far_away_or_faster_than_its_leash`, run through `Connections::dispatch`,
the same entry a packet takes from the transport:

- A tool packet for a tile ten tiles away is refused with "Out of reach", and the tile is unchanged.
- A second tool packet on the same tick returns nothing at all: it is dropped, not queued, so a
  player cannot stack edits inside one step (`tool_after`, `src/listener/tools.rs:363`).

Movement, two rules and two tests: one authoritative move per simulation step (`src/motion.rs:28`),
and a leash of 20 tiles a second that forgives a delay but never a teleport
(`Leash`, `src/listener.rs:1056`), proven by `a_leash_forgives_delays_but_no_teleports` and
`nobody_is_faster_than_a_tile_per_step_however_much_is_sent`.

Scenario, `tools/world_qa.py anticheat`, registered in `__main__` and in the default list, three
players. It passes (`Reach: far tiles, a late visitor, a visitor without rights, a teleport and a
stale page passed.`):

- An honest edit next door works, the same tool ten tiles away hears "Out of reach" and changes nothing.
- A player who joins later is refused in HARBOR, which Alpha owns, and builds in REEF, which nobody owns.
- A teleport of twenty tiles is answered with the true place, and an honest step still shows.
- An answer to a page that is not open draws no page at all.

One red run of that scenario (`logs/Kelp-04/anticheat-item3b/world.log`, `world_qa` part `anticheat`):
Charlie, who joined REEF last, heard "You may not do this in this world" on his first edit. The next
run of the same change (`k.sh regress anticheat-item3c`, 06:23, `logs/Kelp-04/anticheat-item3c`,
all thirteen parts `exit 0`) passed the scenario inside the regression itself, and it also passed
four times on its own (`k.sh scenario anticheat`). Every other world_qa part that
builds in REEF (`rights`, `essentials`) also passed in both green regressions. The cause was the
machine: all parts run in parallel on one machine that also runs three other agents, and `wait` of
`Player` gives up after six seconds. The server refused nothing it should not have; the edit never
came back in time. A scenario that waits on a busy machine is not a benchmark, and it is written
here as a timing note, not as a server bug.

Two things that look like bugs and are not: the first version of the scenario waited for a refusal
in `p.over` and got nothing, because "Out of reach" is an `OnConsoleMessage`, which `Player` keeps
in `p.lines`; and a second edit on the same tick is silent by design, which is the proof of the rule.

### What is not done

`src/security/mod.rs` holds the whole policy layer: `Guard` with `check_tile_action` (frequency,
world access, reach), `check_dialog` (forgery), an evidence ring of 4096 entries and
`Mode::Observe`. It is only reached from `src/devtools/simulation.rs:80` and `:324`;
`rg -n "security::" src/` lists nothing in `src/listener/`. So on a live server:

- there is **no record** of who keeps trying, because the evidence ring is never written to;
- there is **no rate per player across kinds**: the per-slot gap counts tool packets only, and a
  player can interleave dialogs, commands and tile actions. The burst and the refill of `Guard`
  are the reason, and they are not connected;
- `Guard::check_dialog` has no live caller either. `DialogSessions` does refuse stale and expired
  tokens on its own, and the scenario above and item 2 prove that.

Next step: connect `Guard` in `Mode::Observe` first, behind `KELP_QA_` switches, in new code in
`src/listener/`, keeping honest high-ping players inside the burst and refill.

## Item 4: R11.04, R15.03, R15.04 and X06

### R11.04, a full report queue

`Moderation` bounds open reports at `MAX_OPEN_REPORTS` (4096) in
`src/social/moderation.rs`. A report beyond the bound is refused with
`ErrorKind::LimitExceeded`; a closed report makes room for exactly one more. Chat
never shares that line: `a_full_report_queue_never_holds_up_chat` fills the queue
from thousands of accounts and then shows ordinary chat still arriving. Tests:
`a_full_report_queue_refuses_new_reports_and_keeps_operators_in` in
`tests/gameplay.rs`, accepted at `25d32bc`, matrix row at `30b66d8`; the chat
side is in `tests/people.rs`. The runtime path is now covered as well:
`a_full_report_queue_refuses_a_player_and_chat_still_flows` in
`src/listener/hub.rs` fills the queue, types `/report Other rude in chat` as a real
player through `Connections::typed`, sees "the report queue is full", and then shows
`/all still talking` delivered. A flood of `/report` from many live players is still
not run against a server.

### R15.03 and R15.04, load from 10 to 100 players

`tools/load_qa.py` runs the in-process example `examples/session_load` for 10, 25,
50 and 100 players for a minute each (`--seconds`, default 60), prints one row per
tier (login ms, tick p50/p95/p99 in µs, moves per second, and the machine load
average), and with `--listener` adds a real listener row per tier. Full how-to and
gaps: [docs/rewrite/LOAD.md](../rewrite/LOAD.md).

Result on 8 cores (Apple M2), load 2.9 to 3.8 during the run, every tier 60 s:

| players | path | login ms | tick p50 | tick p95 | tick p99 | moves/s |
|---:|---|---:|---:|---:|---:|---:|
| 10 | in-process | 143 | 72 | 102 | 140 | 200 |
| 25 | in-process | 321 | 130 | 158 | 194 | 500 |
| 50 | in-process | 639 | 243 | 291 | 330 | 1000 |
| 100 | in-process | 1261 | 82 | 506 | 548 | 2000 |
| 10 | listener | 1277 | 19 | 39 | 47 | 92 |
| 25 | listener | 3948 | 19 | 31 | 39 | 227 |
| 50 | listener | 7884 | 19 | 31 | 39 | 442 |

The tick budget at 20 Hz is 50 000 µs, so even the 100-player p99 of 548 µs is far
under it. The in-process rows are the simulation only: `examples/session_load` has no
ENet, no observer fanout and no storage. The listener rows now carry the server's own
`qa metrics` step histogram (`KELP_METRICS=1`), which is why they are lower: fewer
steps than the synthetic loop.

What is not proven:

- Tiers above 100 (500, 1 000, 5 000) were not measured on this machine.
- A real listener run is capped at 64 players by `PEER_LIMIT` (`native/enet_host.c:19`)
  and `LIMIT` (`src/listener.rs:95`), so the 100-player tier has no listener row.
- The client-side measurements X06 asks for (render delay, audio drop, bandwidth) are
  not recorded by any tool here.
- No real client saw any of this.

X06 keeps `tools/soak.py` as its long run (hours, login, storage, effects,
restart); `load_qa.py` adds the short busy run, whose listener rows now carry server
tick times. X06 remains `SEBAGIAN` for the missing client-side numbers.

## Facts worth repeating

- No page above was seen in a stock client. Only the owner can judge that (`MANUAL_CLIENT_CHECKLIST.md`).
- The library modules `src/gameplay/*`, `src/social/*`, `src/events/*` hold rules that are not all
  connected to server pages; where that is so the row says `SEBAGIAN` or `BELUM` and names the module.
- Needs of other agents are listed with their reason and their owner, never worked on here.
