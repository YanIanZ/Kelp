# Legacy architecture and preservation matrix

The discovery snapshot covers the local Rust HTTPS tree (base 2bca2a7) and nested game tree (base 8b59cfa). Both have local edits. These revisions alone cannot reproduce the working files. Freeze an owner-reviewed source snapshot before differential testing. Paths below resolve under the game tree's src directory unless qualified. GTYD/source/src and GTYD/source/http are C++ references for discrepancies. Their behavioral parity remains open.

## Execution and ownership

In server.rs, Server::run boots carnival instances and calls poll until shutdown. Each poll drains up to 100 ENet events, dispatches connect, disconnect and receive handlers, flushes dialogs and transport, then services elapsed timers. The one-second path runs Lua, recipes, plant growth, timers, spawners, steam and player effects. Weather has a separate minute threshold. Idle polls sleep for 1 ms. These are scheduling constants, not latency measurements.

Session state is associated with a peer via server/core/session_slot. World checkout and checkin surround dispatch. save_open_sessions persists dirty worlds, using a cleaned snapshot for temporary carnival tiles, and queues player saves. Shutdown invokes save_open_sessions_now before capture stops. Preserve single-writer ordering until tests demonstrate safe concurrency. Exercise disconnect and shutdown during pending writes. A saved world alone cannot prove player inventory consistency.

## Preservation decisions

Verified requires end-to-end evidence. Partial indicates limited code coverage. Not migrated means no replacement established. Deprecated requires an approved removal. No row is verified or deprecated. Direct means preserve behavior and fixtures subject to source rights. Refactor means preserve semantics while moving ownership to the new runtime. Rewrite applies to the named boundary only. No removal is approved. The checks are required evidence, not reported passes.

| Feature | Source | Decision and acceptance check | Status |
|---|---|---| --- |
| HTTPS, discovery, cache, DoH, landing | outer rust/src/http, core | Refactor service startup. Compare status, headers, cache invalidation and discovery payloads. | not migrated |
| TLS, request filters, proxy trust | outer rust/src/security | Rewrite policy configuration. Reject untrusted forwarding headers and test request budgets. | not migrated |
| Catalog and offline tools | outer rust/src/scrape, data/catalog, net/capture_tools | Refactor as isolated tools with sanitized offline inputs. Verify deterministic export and secret exclusion. | not migrated |
| UDP, ENet, relay, framing | net/enet, proto, relay, proxy_udp | Refactor ownership. Compare encoded frames, channel order, reconnect and malformed lengths. | partial (directional capture checks and loss recovery) |
| Session admission, guest, account, rename | game/login, growid_rename, db/password, server/systems/guest | Refactor. Test rejected credentials, duplicate login, stale peer handles and rename recovery. | partial (local registration, persistent credentials and ticket revocation) |
| Flood controls and anti-cheat | net/udp_guard, login_monitor, server/systems/anticheat, shield | Refactor. Verify movement tolerance, rate recovery, replay handling and false positives. | not migrated |
| Profiles, inventory, clothing and effects | game/player, playmods, wardrobe, server/items | Direct rules. Compare stack caps, equipment slots, effect expiry, consumables and relog. | not migrated |
| Movement, presence and synchronization | server.rs join_world, send_full_map, broadcast_world, server/player | Refactor. Compare two-client joins, movement, leave, reconnect and visibility. | partial (persistent listener with authenticated movement and spatial cleanup for one session) |
| World generation, maps, unload and recovery | world/world, carnival_gen, server.rs unload_idle_worlds | Refactor lifecycle. Compare tile extras, drops, transient tiles and dirty unload after failed writes. | partial (offline world snapshot tools only) |
| Access, locks, doors, VIP and portals | server/blocks/locks, block_doors_ports, vip_presence | Direct rules. Test owner, guest, revoked access and denied destination. | not migrated |
| Place, break, farm, harvest, machines | server/blocks/edit_tile, tile_yield, block_machines, world/world_machines | Direct rules. Compare elapsed growth, yields, recipe costs and repeated requests. | not migrated |
| Drop, trash, pickup and NPCs | server.rs handle_drop_trash, handle_npc_interact, server/leftovers | Refactor state changes. Race two collectors and reject stale interaction IDs. | not migrated |
| Item format and update frames | items/dat, loader, writer, update_frame | Direct codecs. Compare round trips, truncated records and client update behavior. | not migrated |
| Trades and recovery | server/economy/trade, trade_ledger | Refactor persistence. Repeat crash_between_saves_is_replayed_once and two_players_trade_items with fixtures present. | not migrated |
| Lock denominations, bank, gems | world/world_lock_bank, server/economy/econ_bank, gem_gift | Refactor. Reconcile WL, DL, BGL and gems separately across failed transfers, overflow and restart. | not migrated |
| Store, auctions, vending, supporter | server/economy, server/blocks/block_vending | Refactor checkout. Verify stock, prices, refund behavior, duplicate receipts and contention. | not migrated |
| Friends, guild, mail and mentoring | server/player/social, guilds, server/systems/mailbox, mentorship | Direct rules. Check blocked users, role changes, delivery deduplication and persisted membership. | not migrated |
| Commands, moderation, staff, console, panel | server/admin, game/panel_control_full, net/console_input | Rewrite authorization boundary. Test every entry point with revoked roles, audit side effects and secrets. | not migrated |
| Dialogs, onboarding, themes, sidebar | game/dialog, server/dialogs, server/systems | Refactor dispatch. Compare response routing and reject stale or forged dialog state. | not migrated |
| Lua callbacks, hosts, recipes | game/lua_events, scripting, server/blocks/block_lua_recipes | Refactor lifecycle. Verify ordering, callback errors, resource limits and host permissions. | not migrated |
| Seasonal activities, challenges and rankings | server/activity | Direct rules. Replay event boundaries, monthly resets, reward claims and carnival cleanup. | not migrated |
| Fishing, surgery, pets, combat, dungeons | server/activity, server/dungeon, server/systems | Direct rules. Compare seeded rounds, disconnect recovery and unique reward issuance. | not migrated |
| Quests, achievements and custom features | server/systems, data/questlines, data/role_ids | Direct rules. Verify progress, title unlocks, reward idempotency and restart. | not migrated |
| Voice, panel events and integrations | server/systems/voice_bridge, scripting/lua_panel_events, net/pipe_service | Refactor adapters. Test unavailable peers, authorization and bounded queues. | not migrated |
| Account storage and caching | db/store, postgres, pg_handle, redis_handle | Refactor repositories. Verify backend parity and restore. redis_handle contains MockRedis. Require evidence of a real driver before enabling Redis. | partial (offline SQLite snapshot tools only) |
| Diagnostics, host setup and shutdown | util, net/firewall, capture, main.rs | Refactor. Check opt-in privileged operations, redaction, flush failure and clean shutdown. | not migrated |

## Source index

The following local Rust file stems enumerate the discovery scope, including nested modules. Presence does not establish dispatch reachability. Match each handler to a call site, feature flags and a regression case before closing its row. Verify fixture availability explicitly because fixture-dependent tests may exit early. Assets, generated data, proprietary binaries and live records require separate review before distribution.

### rust/src (35 Rust files)

- `.` — `main`
- `core` — `config`, `gtconfig`, `gtutil`, `log`
- `http` — `aio`, `app`, `cache`, `doh`, `gtcache`, `landing`, `mime`, `stages`, `vendor`
- `scrape` — `audit`, `coverage`, `crawl`, `extract`, `gtmsg`, `interact`, `items`, `official`, `scrape`, `worlds`
- `security` — `blackhole`, `harden`, `layers`, `net`, `protect`, `proxy`, `reputation`, `security`, `shield`, `shield_core`, `tls`

### server/legacy-rust/src (276 Rust files)

- `.` — `config`, `lib`, `main`, `server`
- `bin` — `wureta-relay`
- `data` — `catalog`, `game_generator`, `growmoji`, `hash`, `immortal_title`, `mined_catalog`, `retired_auction`, `role_ids`, `text`
- `db` — `password`, `pg_handle`, `postgres`, `redis_handle`, `store`
- `game` — `base_server`, `dialog`, `dialog_layout`, `gacha_rates`, `growid_rename`, `login`, `lua`, `lua_events`, `lua_recipes`, `official_store`, `panel_control_full`, `player`, `playmods`, `shop`, `wardrobe`
- `items` — `client_profile`, `dat`, `kind`, `loader`, `mod`, `provider_speed`, `punch`, `rtpack`, `update_frame`, `writer`
- `net` — `ac_watch`, `action_fields`, `blacklist`, `capture`, `capture_tools`, `capture_worlds`, `console_input`, `enet`, `firewall`, `login_monitor`, `pipe_service`, `proto`, `proxy_udp`, `relay`, `udp_guard`
- `scripting` — `lua_callbacks`, `lua_common`, `lua_engine`, `lua_fwd`, `lua_globals`, `lua_hosting`, `lua_item`, `lua_panel_events`, `lua_player`, `lua_tile`, `lua_world`, `mod`
- `server/activity` — `activity_balloonwarz`, `activity_balloonwarz_data`, `activity_boss_ghost`, `activity_carnival`, `activity_carnival_calendar`, `activity_carnival_extras`, `activity_carnival_extras_data`, `activity_carnival_worlds`, `activity_events`, `activity_events_gen`, `activity_festival`, `activity_fish_training`, `activity_fish_training_data`, `activity_fishing`, `activity_fishing_data`, `activity_geiger`, `activity_guild`, `activity_guild_challenge`, `activity_guild_event_data`, `activity_guild_gen`, `activity_halloween`, `activity_hospital`, `activity_mines`, `activity_mines_data`, `activity_minigames`, `activity_minigames_data`, `activity_minigames_rounds`, `activity_monthly`, `activity_monthly_data`, `activity_petbattle`, `activity_petbattle_data`, `activity_petbattle_engine`, `activity_rankings`, `activity_startopia`, `activity_startopia_data`, `activity_surgery`, `activity_valentine`, `activity_valhowla`, `activity_wolfworld`
- `server/admin` — `admin_accounts`, `admin_items`, `admin_misc`, `admin_mod`, `admin_server`, `broadcast`, `commands`, `console`, `inspect`, `punish`, `roles`
- `server/admin/staff` — `mod`, `store`
- `server/admin/staff/store` — `tests`
- `server/blocks` — `block_doors_ports`, `block_doors_ports_door`, `block_doors_ports_vip`, `block_doors_ports_world`, `block_lua_recipes`, `block_machines`, `block_machines_dialogs`, `block_machines_mag`, `block_recipes`, `block_recipes_data`, `block_small`, `block_small_data`, `block_vending`, `block_vending_store`, `blocks`, `break_special`, `chemsynth`, `dropedit`, `edit_tile`, `locks`, `locks_dialog`, `tile_yield`, `tile_yield_drop`, `tile_yield_items`, `vip_presence`, `wrench`
- `server/core` — `peer_identity`, `session_slot`, `util`
- `server/dialogs` — `dlg_1`, `dlg_1_b`, `dlg_1_c`, `dlg_1_d`, `dlg_2`, `dlg_3`, `dlg_blast_worlddefault`, `dlg_buyslot_buyingmachine`, `dlg_login_exchange`, `dlg_marketplace`, `dlg_news_shop`, `dlg_news_shop_data`, `dlg_pet_donation`, `dlg_role_quest`, `dlg_salesman`, `dlg_social`, `dlg_spray_growpass`, `dlg_spray_growpass2`, `dlg_spray_growpass3`, `dlg_winter_kit`, `dlg_wizard`, `dlg_world_swap`, `official_ui`, `official_ui_data`
- `server/dungeon` — `dungeon`, `dungeon_data`, `dungeon_league`, `dungeon_net`, `dungeon_sim`, `dungeon_state`, `dungeon_world`
- `server/economy` — `auction_house`, `econ_bank`, `econ_daily`, `econ_games`, `econ_shop`, `econ_state`, `featured_shop`, `gem_gift`, `official_store_srv`, `qris_image`, `shop_actions`, `supporter`, `trade`, `trade_ledger`
- `server/items` — `clothing`, `clothing_items`, `consum_early`, `consum_late`, `consum_winter`, `consumables`, `item_info`, `setconsum`, `ultimate`, `wardrobe_dlg`
- `server/leftovers` — `leftovers_items`, `leftovers_logs`, `leftovers_pickup`, `leftovers_state`, `leftovers_world`
- `server/player` — `guilds`, `lava`, `pair`, `player_cmds`, `playmod_loop`, `presence`, `self_wrench`, `social`, `wrench_style`
- `server/systems` — `achievements`, `ai`, `anticheat`, `birth_certificate`, `biweekly`, `biweekly_data`, `client_update`, `crime_battle`, `dialog_theme`, `epic_goals`, `events`, `gadgets`, `guest`, `loops_extra`, `mailbox`, `mentorship`, `mentorship_data`, `pvp_card_battle`, `questline`, `questline_server`, `seed_diary`, `shield`, `shield_core`, `sidebar`, `steam`, `voice_bridge`, `world_menu`, `world_notices`
- `server/systems/anticheat` — `actions`, `config`, `engine`, `integrity`, `physics`, `replay`, `response`, `staff`
- `server/systems/gadgets` — `cybot`, `lobster_trap`
- `util` — `background_threads`, `crash_handler`, `hex_color`, `platform_compat`, `platform_time`, `random_range`, `utils`
- `world` — `carnival_gen`, `guild_info`, `official_import`, `official_map`, `silkworm`, `world`, `world_info_full`, `world_lock_bank`, `world_machines`

### server/legacy-rust/tests (36 Rust files)

- `.` — `items_dat`, `join_trace`, `load_test`, `official_worlds`, `postgres`, `relay_capture`, `served_cache_sidebar`, `server_birthcert_blast`, `server_birthcert_migrate`, `server_console`, `server_drops_persist`, `server_eitem`, `server_eitem_punch`, `server_entrance`, `server_friends`, `server_gems`, `server_ghost`, `server_guest`, `server_jim_titles`, `server_login`, `server_mailbox`, `server_movement`, `server_pickup`, `server_profile`, `server_questline`, `server_role_quest`, `server_sidebar`, `server_staff`, `server_store`, `server_store_checkout`, `server_store_tiles`, `server_supporter`, `server_tesseract`, `server_title_aurora`, `server_trade`
- `common` — `mod`
