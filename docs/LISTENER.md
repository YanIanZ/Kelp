# Local UDP listener

The Unix QA mode runs a persistent ENet host on an ephemeral IPv4 loopback port. Use an unprivileged test account on a trusted machine. The helper rejects root and mismatched real and effective user or group IDs. It disables core dumps and caps the descriptor limit at 32. Supply a reviewed local legacy source tree. macOS launches the helper via native/helper.sb. Other Unix platforms require external isolation. The ENet fork emits a packed-member alignment warning in protocol.c on macOS.

## Reproduce the external test

From the Kelp workspace with Cargo, Python 3, Bash and a C compiler installed, set LEGACY to the absolute path of the trusted legacy Rust repository.

```sh
cargo build --locked
bash tools/build_transport.sh "$LEGACY"
python3 -B tools/listener_qa.py
```

The test creates a temporary account store, starts the actual binary, registers a new account, tests name collisions and wrong passwords and exchanges a one-use ticket for a connection. An independent native client verifies that motion carries the server's player ID. It tests replay rejection, SIGINT cleanup, restart, invalidation of a pending ticket and login using the saved account. Two independent C clients also authenticate concurrently and verify separate server-issued player IDs and movement responses. Only synthetic credentials are used. No legacy database or asset is needed.

## Isolated client

`tools/qa_client.py` needs no DNS, `/etc/hosts` entry or trusted certificate. All
addresses, the server name and the certificate come from one file, `client.json`,
and only `127.0.0.1` is accepted.

```sh
cargo build --locked && bash tools/build_transport.sh "$LEGACY" "$TARGET/transport"
python3 -B tools/qa_client.py up --nemo ../Nemo/target/debug/nemo
python3 -B tools/qa_client.py login PATH/client.json
```

`TARGET` is the Cargo target directory. `up` starts a private Kelp and Nemo on free
ports with their own accounts and prints the path of `client.json`. State is deleted
at the end unless `--root` names a directory. Add `--check` to log in once and stop.
`probe` only reads discovery and is safe on any local server. `login` creates an
account, so it refuses servers that `up` did not start.

A stock client cannot use this file. It has the host names `www.growtopia1.com` and
`www.growtopia2.com` built in, and no setting for another address is known, so it
needs local name resolution as described in the
[checklist](qa/MANUAL_CLIENT_CHECKLIST.md).

## Manual service

Choose an unused short physical path in a private operator-controlled directory outside Git. Its parent must exist. Use the same path on restart and skip initialization.

```sh
cargo run --locked -- init-accounts "$KELP_QA_ROOT"
cargo run --locked -- loopback "$KELP_QA_ROOT" target/transport/enet_host
```

The process prints the port in a ready event. Stop with SIGINT or SIGTERM. Never expose or forward this port. No public login or game client integration is enabled. A control.sock left by a crash is replaced if nobody listens on it. Anything else in its place stops the start.

The mode-0700 directory has a format marker, and everything else is in `database/kelp.redb`. Preserve owner, modes and marker in any offline backup. An account is a record under its ID, and a second record leads from the normalized name to it. A crash before the name is stored can leave an ID without a name, which is no account. A directory of an earlier build, with a file for each account, is refused until [`dev ledger-migrate`](engineering/PERSISTENCE_STATUS.md#versions-and-rollback) has moved it. New account IDs come from OS randomness. Existing directories are refused by initialization. The runtime loads no Wureta credentials, profiles, inventories or roles.

## Local control protocol

The private Unix socket control.sock accepts one request per connection. Three unsigned bytes specify operation, name length and password length. Send the name and password bytes next. Names contain 3–20 ASCII letters or digits and compare case-insensitively. Passwords are 12–128 bytes. Operation 1 registers an account and returns byte 1. Operation 2 verifies the password and returns a length byte followed by the single-use ticket. A zero response indicates rejection. Treat connection failure as indeterminate. Password work happens on a blocking worker and can finish after a ten-second control timeout. Another password operation is rejected while that worker is still active. Retry login before repeating registration. See tools/listener_qa.py for a caller that never prints the ticket.

Use synthetic accounts only. The socket trusts the OS account. Registration is serialized and paced, with no production lockout policy or remote identity proof. UDP packets are not encrypted. Client tickets are valid until consumed, revoked or expired. A new login invalidates earlier sessions.

## Runtime limits

Rust owns the Comfort engine, 64 slot bindings and the session vault. The host sends one ENet event at a time through bounded pipes and waits for a disconnect mask and optional reply. A reply can also carry one large packet for another connected client, which delivers the map of a world that had to be created first. Build the helper and the server from the same revision. A four-second IPC timeout stops the runtime. The helper disconnects a receiving peer when its ENet send queues have 64 or more commands. Each peer has a maximum application packet size of 8196 bytes and a waiting-data threshold of 65536 bytes. QA covers protocols 228 and 230. The host accepts one movement per player per simulation step and returns the authoritative position to the same peer. Native world and player actions are described below. Worlds are stored. On disconnect or expiry the player and spatial entry are removed. Inventory and world edits persist. Stock client rendering, full gameplay and load validation remain open.

For local Growtopia 5.63 compatibility checks, set `KELP_QA_PROTOCOL=230`.
The default remains 228. Set `KELP_QA_PORT` to retain a loopback UDP port between
restarts. `KELP_QA_TRACE=1` records up to 64 peer and login outcome events to
stderr, with slot, numeric protocol when parsed and result only.

Set `KELP_QA_ITEMS` to a local item catalog to exercise native logon
initialization. This mode sends the client's logon callback with the catalog
checksum after ticket redemption. It leaves the session authenticated without spawning a player. On
`refresh_item_data`, Kelp sends the catalog verbatim over ENet. The transfer is
limited to a catalog of at most 8 MiB and to two active QA sessions that have
requested it. The independent C client supports `logon` and `catalog` modes.
Native QA sends a world-selection menu with the generated KELP world. The menu
is sent after logon and again on `enter_game` when the client completes item
initialization. A client that says nothing for five seconds after it asked for the item file gets the
menu anyway. `join_request` for KELP sends the Comfort map
and local spawn in order. The independent client can assert this flow with
`world` mode. Observer rosters follow active Comfort worlds.
An item file of a private server asks for pictures that stock clients do not have. Make one without
them first: `python3 tools/stock_items.py ITEMS.DAT Growtopia.app/Contents/Resources OUTPUT`.

For a remembered WebView login, control operation 3 accepts the same name and
password as operation 2 and returns two length-prefixed tickets in order:
game admission, then browser refresh. Operation 4 uses a zero name length and
a length-prefixed browser refresh token and returns a fresh game ticket and a
rotated browser token. The browser vault is process-local, separate from game
admission, and expires grants after 15 minutes. Normal password login without
remembering revokes any remembered grants for that account.

Every native menu includes `SetHasGrowID` before world selection with the verified account
name and an empty credential field. This lets the client process the native
identity callback without disclosing the password over UDP. Whether the
client displays the name without a saved password is an acceptance test.

REEF is a separate destination. The native QA listener maps START and KELP to the same
server-owned KELP world. Names are ASCII case insensitive. A missing, duplicated or invalid name returns OnFailedToEnterWorld without spawning.
Names contain 1–24 ASCII letters or digits and are stored uppercase.
START, KELP and REEF are reserved. Other names create worlds on first entry.
The first successful entrant owns the runtime listing. Rejoining with another
account never transfers ownership. Four created worlds per account and 32
per process are allowed. Existing destinations remain joinable at capacity.

The menu has the parts of the original: Top Worlds with the fullest first, My Worlds in green and
Recently Visited Worlds in grey, the last ten that are still there. Favorites come between them.
The category button opens Default, Top Worlds, Random, Your Worlds and Favorites.
Counts are snapshots of spawned players, refreshed on each menu request.
Ties sort alphabetically.
Ownership and world contents are stored and survive a restart.

## Native QA observers

Build the Rust server and native helper together. The 12-byte pipe header
contains a little-endian disconnect mask (8 bytes), direct payload length
(3 bytes), then an observer count (1 byte). A direct response is followed by
at most 128 frames, each an 8-byte recipient mask, 2-byte length, and up to
512 bytes of server-authored data. No native pointers or ticket data appear
in these frames. Revert both binaries together for rollback.

Only spawned peers sharing the same world participate. A new peer
receives the map and local avatar before the existing roster. Other players
receive a remote spawn, accepted movement positions and reliable OnRemove
when membership ends. The first position per sender and observer after either
enters a world shares the reliable channel with spawn and removal. The helper
resets both directions of its 64-slot delivery mask on ordered entry bundles.
Movement is reliable, because clients send one only when something changes. Slow peers
skip it at 64 queued commands and disconnect at 512. Every movement carries the state and
speeds of its client. A player may cover 20 tiles a second and 8 at once, not through
walls. Otherwise `OnSetPos` tells the client where the player is. Each active world has an independent recipient mask.

From Nemo run tests/kelp_qa.py with --observers and a matching Kelp target.
One client joins KELP and the other START. Both check distinct spawn IDs,
the entrant sends a sample and the observer checks the server-assigned ID,
position and departure. This is packet evidence only.

## Private control v1

Prefix the existing control request with two bytes `ff 01` (hex).
The remaining header is three unsigned bytes for operation, name length,
and secret length, followed by name then secret. Operations 1–4 retain
their original responses. A name is at most 20 bytes and a secret at most
128. The largest response contains two length-prefixed 128-byte tokens.
Unsupported versions fail closed. Existing unprefixed Nemo clients can
still use operations 1–4.

Operation 5 is v1 only. Send a zero name length and the current refresh
token. A one-byte success (1) acknowledges account-wide refresh and
game credential revocation and removal of expired players from Comfort.
Transport notification follows asynchronously. Replays fail (0).
A lost response leaves the caller uncertain. Discard browser credentials
and require fresh authentication. No public logout route is added here.

Operation 7 is v1 only. It is operation 3 with a reason after the zero of a refusal:
1 for an account that does not exist, 2 for a wrong password and 0 for anything else, such
as a busy password worker. Nemo counts wrong passwords, because only it knows the network of
a player. Kelp itself does not lock accounts.

Browser logins last 15 minutes and end with the process. With `KELP_QA_REMEMBER_DAYS` set to 1
to 90 they last that long after the password was typed and survive a restart. The database
holds their digests. Nemo needs a session cookie of the same
length, see `session_seconds` there.

## Native terrain and player entry

The first successful world allocation uses the normalized name as its seed.
Default geometry is 128 by 64 tiles with the layout of Wureta: level ground at half height,
rocks in 2 of 51 tiles below, lava in 16 of 76 tiles of the last four rows, then six rows of
bedrock. The door stands in the middle, not at a random column. The catalog has to contain
soil 2, lava 4, bedrock 8, rock 10 and background 14.

Entry searches outward from the center for an unoccupied supported body.
A full or obstructed surface returns OnFailedToEnterWorld. In the server a
player has the size of the avatar, 20 by 30 pixels.
Re-entry keeps current tiles but chooses a new safe landing. Edits are stored and
survive a restart.

## Main exit and respawn

The native entry bundle sends the map, inventory, local avatar and an entry notice
with the current population. Each new world has a passable EXIT on
protected bedrock at the central landing. The catalog must also support
main door 6. The map v21 tile includes its door metadata.

Activate the door within 1.5 tiles to return to selection. The normal
quit-to-exit action remains available anywhere. Respawn prefers a valid checkpoint. Otherwise it chooses an
unoccupied surface near the entrance, ignores client coordinates and
retains the current player ID. The cooldown is two simulation seconds.

Type `/checkpoint` on safe ground and wait for “Checkpoint saved.”
Each account has one return point across worlds. Entering the same named
world after login rechecks that point. Standing on lava after an accepted
movement triggers immediate respawn even during the manual cooldown.
The starter inventory contains a fist and wrench.

## Tool use

Select Fist and target Dirt or Rock within four tiles. One hit collects
one block. Select the block and target empty space to place it. Wrench
shows the tile name, coordinates and background in a themed dialog.
Starter tools are granted on entry. Collected resources travel with
the account across worlds and restarts, up to 200 of each.
With an item file most broken blocks are lost and leave a seed or gems. What a broken block leaves lies on the ground until somebody touches it. The bag has buttons to
drop and to trash, see [the ground](rewrite/GROUND.md).
Use disposable test worlds. In a world with an owner, visitors need a role to build.

## Store

With `KELP_QA_BLOCKS` the store is that of the original game: Home, Locks And Stuff, Item Packs,
Awesome Items and Weather Machines, with the tab pictures, pack pictures and gem prices that
players know. The packs are in `src/listener/wares.rs`. A pack is shown only if Kelp has
everything in it, so it appears by itself once its last item is there. Left out are packs of
chance, Growtokens, vouchers, and jammers and other things that would do nothing.
`/find` asks the price of the store for what the store sells.

### Kelp Supply

The small store of earlier builds, without `KELP_QA_BLOCKS` or with `KELP_QA_STORE=supply`.
Scenarios use it to get something to build with.

Open Store while inside a world. Every account starts with 100 gems.
Ripe trees have more. Gems have no cash value and cannot be bought.

| Pack | Gems |
| --- | ---: |
| 10 Dirt | 10 |
| 5 Rock | 15 |
| Garden plot, 30 Dirt | 25 |
| Quarry, 12 Rock | 30 |
| Campsite, 10 Dirt and 3 Rock | 16 |
| Cliff cabin, 20 Dirt and 8 Rock | 35 |
| Harbor works, 45 Dirt and 15 Rock | 65 |

The page follows the store of Wureta: tabs, the deal of the day first on Home, then for each
pack what you get and what it is for. Home rotates a daily deal at midnight WIB, once per account per day.
Blocks includes bulk discounts. Bundles grants both materials together.
History shows up to five recent purchases. Type `/receipts` to see the
same quantities and prices in your personal theme.

The balance is sent when opening Store and once a purchase is stored.
Reopen Store after each attempt or after 60 simulation seconds.
A full stack (200) or insufficient balance prevents the entire purchase.

## Personal dialog studio

Type `/dialogs` in a world. Enter a title (28 ASCII characters), message
(96), background and border as RRGGBBAA, and text and heading color codes.
For example 102030FF is opaque navy and 00FFCCFF is mint. Preview before
saving. Preview defaults resets the draft only. Type `/panel` to display
the saved card. The Wrench inspector uses these same colors.

## Storage, terrain and dialogs

There is one implementation of each and no switch.

- Gems, bags and worlds are in one ledger, `database/kelp.redb`. Every account starts with 100 gems. See
  [persistence](engineering/PERSISTENCE_STATUS.md), also for upgrades and going back.
- Worlds come from `kelp_server::worlds::generation`. With `KELP_QA_BLOCKS` and an item file
  that has all its blocks, new worlds of 128 by 64 tiles are the cove of
  `src/listener/cove.rs`, otherwise level ground. `KELP_QA_TERRAIN=features` always makes level
  ground with dungeons and islands. A stored world keeps the shape it was made with.
- Bit 15 of a tile marks what was made with the world. Such a block leaves no goods, seed or
  gems. The mark goes with the block, so the same block pays again once a player puts it there.
- `/dialogs` and `/panel` run on `kelp_server::dialogs`.

`KELP_QA_STORAGE`, `KELP_QA_DIALOGS`, `KELP_QA_PERMISSIONS` and `KELP_QA_TERRAIN` still accept `toolkit`, for
existing scripts. Any other value stops the start, because what it selected is gone.

At the end Kelp prints how long it worked on single events: `events`, `over_10_ms`,
`over_50_ms` and `slowest`. `across`, `up` and `down` are the fastest movement accepted
from any player within a second, in tiles.

`tools/soak.py SERVER TRANSPORT MINUTES` keeps three players busy for as long as wanted
and prints memory, processor time and the size of the ledger.

## Rights, chat and market

Select a player with the wrench, or type `/profile NAME`, to see their profile. `/profile`
alone shows your own. Its buttons and those of a trade type the same commands as a player
would, so rights, limits and sanctions apply. An offer that changes takes back both
acceptances, and a confirmation counts only for the offer that was shown.

There is no menu of everything. The player menu, with the wrench on oneself, has the picture
buttons of Wureta, and each other feature has its command, see `/help`. `/friends`, `/who`, `/world info`, `/auction list` and similar commands open their page.
Pages show only what the player may do, and the commands behind them check again.

| Command | Effect |
|---|---|
| `/warp WORLD` | Goes to a world that exists. One journey every 15 seconds |
| `/sethome`, `/checkpoint` | Keeps this spot as home, also after a restart |
| `/home` | Goes to that spot, in this or another world |
| `/respawn` | Back to safe ground |
| `/msg NAME TEXT`, `/r TEXT`, `/me TEXT` | Private line, answer to the last one, action. Need `KELP_QA_SOCIAL` |
| `/worlds`, `/stats`, `/time` | Worlds and players, uptime, time in Western Indonesia |
| `/kick NAME`, `/pull NAME` | Moves a player with a lower role to the entrance, or to oneself. Needs the right `access` |
| `/world ban NAME` | Puts a player with a lower role out until `/world remove NAME` |

Flags and their dependencies are listed in the
[integration status](reports/INTEGRATION_STATUS.md#flags). Players type `/help`.
Rebuild the transport tools first, because the helper changed.

```sh
python3 -B tools/world_qa.py "$TARGET/transport"
python3 -B tools/nemo_contract_qa.py "$NEMO_BINARIES" "$TARGET/transport"
```

## Banning accounts

Accounts named in `KELP_QA_OPERATORS` can type these commands in any world. They need
no other flag.

| Command | Effect |
|---|---|
| `/ban NAME REASON` | Keeps the account out until it is lifted |
| `/tempban NAME 1d12h REASON` | Same for a time, at most 365 days |
| `/unban NAME REASON` | Ends all bans of the account |

A ban closes the connection with the next simulation step and refuses every later login,
including remembered ones. Stored bans also apply when Kelp starts without the storage
flag.
