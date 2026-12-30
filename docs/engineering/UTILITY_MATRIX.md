# Utility matrix

States: NOT_STARTED, IN_PROGRESS, IMPLEMENTED (code without its own test), TESTED
(automated test), VERIFIED (also exercised end to end by `dev simulation`, crash
tests or visual inspection), BLOCKED, RESEARCH.

| Milestone | Capability | State | Evidence or gap |
|---|---|---|---|
| M01 | IDs, geometry, randomness, time, limits, paging, schemas, configuration | VERIFIED | `src/base`, unit tests |
| M02 | Rich text, templates, formatting, validation | TESTED | `src/text`, unit tests |
| M02 | Localization with fallback, plurals, audit | TESTED | One/other and invariant plural rules only |
| M02 | Unicode normalization, grapheme clusters, lookalike detection | NOT_STARTED | Lengths count characters. Needs a dependency decision |
| M03 | Components, builder, validation, registry, router, sessions | VERIFIED | `tests/dialogs.rs`, `dev dialog-test` |
| M03 | Text, HTML and JSON renderers | VERIFIED | `dev dialog-preview` |
| M03 | Native renderer | TESTED | Checked over ENet with the QA client, not yet shown on a stock client. Images, choices, passwords and multiline return errors. Toggles become checkboxes |
| M03 | Multiple choices, rules between inputs, templates, native check | TESTED | `tests/dialog_rules.rs`, `dev dialog-lint` |
| M04 | Messages, audiences, bounded outbox, translation per recipient | VERIFIED | `tests/simulation.rs` |
| M04 | Client packets for each message kind | NOT_STARTED | Needs client evidence per kind |
| M05 | Definitions, catalog, search, JSON, reference checks | VERIFIED | `src/items`, `dev item-validate` |
| M05 | Runtime behavior per item, tag or category | TESTED | `gameplay::ItemBehaviors`, `tests/gameplay.rs` |
| M06 | Containers, transactions, reservations, equipment, metadata | VERIFIED | Random valid and invalid operations over 40 seeds conserve items |
| M07 | Worlds, regions, access, transactions, snapshots, deltas, manager | VERIFIED | `tests/worlds.rs` |
| M08 | 16 presets, terrain, caves, ores, liquids, structures, plants, spawn | VERIFIED | 576 worlds per test run, frozen hashes, images inspected |
| M08 | Rivers | TESTED | `LiquidConfig::rivers`, off in all presets. `rivers_hold_their_water` |
| M08 | Strata, dungeons, sky islands, cave decoration | VERIFIED | `FeatureConfig`, off in all presets. `tests/terrain_features.rs`, images inspected |
| M08 | Surveys and seed search | TESTED | `worlds::survey`, `dev world-survey` |
| M09 | Patterns, strokes, triangles, diamonds, scatter, smooth, repeat, move, stamp files | TESTED | `tests/terrain_features.rs` |
| M09 | Shapes, stamps, flood fill, masks, preview, undo, audit | VERIFIED | `tests/worlds.rs` |
| M10 | Entities, physics, platforms, liquids, triggers, paths, sight | VERIFIED | 24,000 random steps never enter solids |
| M10 | Items on the ground | TESTED | `entities::GroundItems`, `tests/market.rs`. Not in the listener |
| M10 | Health, protection, regeneration | TESTED | `entities::Vitals`, `tests/people.rs`. Not in the listener or in saved players |
| M11 | Profiles, sessions, reconnect, progression, statistics, saving | VERIFIED | `tests/simulation.rs` |
| M12 | Effects with stacking, cues, weather, asset manifest | TESTED | |
| M12 | Playing cues on a client | NOT_STARTED | Needs client evidence and licensed assets |
| M13 | Commands, arguments, help, completion, cooldowns, audit | VERIFIED | `tests/commands.rs` |
| M13 | Durations, positions, flags, suggestions | TESTED | `tests/people.rs` |
| M14 | Role builder, permission catalog, explanations | TESTED | `tests/people.rs`, `dev permission-explain` |
| M14 | Roles, scopes, expiry, denies, escalation checks, access lists | VERIFIED | Unit tests |
| M15 | Currencies, exchanges, idempotency, refunds, escrow, reconciliation | VERIFIED | `tests/value.rs`, `tests/persistence.rs` |
| M15 | Player trade | TESTED | `gameplay::Trade`. Stacks with metadata are not chosen individually. In the listener with `KELP_QA_MARKET` |
| M15 | Kelp Supply on the economy | VERIFIED | `src/listener/ledger.rs`, network QA with SIGKILL, opt-in |
| M15 | Reconciliation of items | TESTED | `Economy::reconcile_items`, checked on every load |
| M15 | Auctions and player-owned shops | TESTED | `gameplay::Auction`, `gameplay::Offer`, `tests/market.rs`. In the listener as commands with `KELP_QA_MARKET`. Stored through `Repository::commit_auction` |
| M19 | Running auctions across crashes | VERIFIED | `tests/faults.rs`, failure at every write, before or after it took effect |
| M15 | Random transactions against an independent model | VERIFIED | `tests/value_model.rs`, journal replayed after every step |
| M16 | Recipes, loot, growth, quests, achievements, dialogue, NPCs, events, rounds, boards | VERIFIED | `tests/gameplay.rs` |
| M16 | Hints for usable blocks nearby | TESTED | `Interactions::available` |
| M16 | Fishing, cooking and gathering | IMPLEMENTED | Combinations of loot, recipe and interaction, without own code |
| M17 | Friends, ignore, groups, mail, reports, sanctions, retention | TESTED | |
| M17 | Chat channels, slow mode, repeats, word filter | TESTED | `social::Chat`, `tests/people.rs`. The filter compares whole words and does not detect lookalike letters |
| M18 | Event bus, guards, tracing, schedule | VERIFIED | `tests/simulation.rs` |
| M19 | Journal, checkpoints, versions, players, worlds, deltas | VERIFIED | Recovery from a cut after every log record |
| M19 | Money, items and tiles in one commit | VERIFIED | Recovery from a cut after every log record |
| M19 | Autosave, shutdown saving, journal trimming | VERIFIED | `listener::ledger` tests, see [persistence](PERSISTENCE_STATUS.md) |
| M19 | PostgreSQL behind the repository | VERIFIED | `tools/postgres_qa.sh` |
| M19 | Storing permissions | TESTED | `Repository::save_permissions`, `tests/faults.rs` |
| M19 | Storing friends, ignore lists, sanctions, reports | VERIFIED | `tools/world_qa.py` |
| M07 | Roles, single rights, audit log, transfer with consent | VERIFIED | `listener::ledger::land`, `tools/world_qa.py`, see [rights](PERMISSIONS.md) |
| M19 | Storage failing at every write, before or after it took effect | VERIFIED | `tests/faults.rs` |
| M20 | Reach, frequency, rights and dialog findings, observe mode, audit | TESTED | |
| M21 | Publishing worlds to the engine, content from a mock Nemo | TESTED | |
| M21 | Signed Nemo releases | VERIFIED | `integrations::registry`, `tools/nemo_contract_qa.py` against the real service. New items are not activated |
| M21 | Listener uses the toolkit | IN_PROGRESS | Dialog studio, terrain, Kelp Supply and world storage, as the only implementation. Client check PENDING_MANUAL_QA. See next steps in the progress file |
| M22 | 25 developer tools | VERIFIED | `tests/devtools.rs` runs all but `benchmark` |
| M23 | Unit, property, crash, contention and limit tests, benchmark | VERIFIED | |
| M24 | Handbook with 13 executable examples covering the 15 requested topics | VERIFIED | `cargo test --doc` |
| M25 | Readiness audit | VERIFIED | [Report](../reports/FOUNDATION_READINESS.md) |
