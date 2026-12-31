# Guilds

Part of R07. Guilds let players form persistent groups with ranks, invitations, leadership
transfer, guild chat, a shared guild vault, and cycle-based member contributions. `/guild`, or
Guild in the Kelp menu, opens the guild pages. Needs `KELP_QA_SOCIAL`.

| | |
|---|---|
| Overview | `/guild` or `/guild info` shows your guild or open invitations |
| Directory | `/guild list` lists all guilds ordered by member count |
| Create | `/guild create NAME` starts a guild (2 to 32 characters). Creator becomes leader |
| Invitations | `/guild invite NAME` (officers and leader), `/guild invites`, `/guild accept ID`, `/guild decline ID` |
| Roster | `/guild members`, `/guild rank NAME member\|officer`, `/guild kick NAME` |
| Leadership | `/guild transfer NAME` hands leadership to another member and steps down to officer |
| Leave & chat | `/guild leave`, `/guild chat TEXT` |
| Vault | `/guild vault` (view), `/guild vault put ITEM COUNT`, `/guild vault take ITEM COUNT` |
| Vault policy & log | `/guild vault policy member\|officer\|leader` (leader only), `/guild vault log` |
| Contributions | `/guild contribute` (view), `/guild contribute ITEM COUNT` |

## Rules

- **Limits:** up to 256 guilds per server, 100 members per guild, and 100 open invitations per
  guild. Guild names are unique case-insensitively. Each guild receives a monotonic serial
  number that is never reused, so a recreated guild with the same name never inherits vault
  items, vault logs, or cycle contributions from a dissolved guild.
- **Invitations:** expire after 24 hours. Expired invitations are refused on accept and pruned.
  Ignored players do not receive an invitation notice.
- **Notifications:** join, leave, kick, rank change, and leadership transfer notify all online
  guild members (respecting each member's ignore list).
- **Rights:** checked again on every command execution, never trusted from an older dialog page.
  Dialog action buttons embed the guild serial (`@SERIAL`) so a page opened in an older guild is
  refused after leaving, switching guilds, or guild recreation. Only officers and leaders can
  invite; only leaders can change ranks, change vault withdrawal policy, or transfer leadership;
  removing a member requires a strictly higher rank.
- **Vault:** any guild member can deposit tradeable items (up to 20 distinct item slots, 200 per
  stack; tools cannot be deposited). Withdrawals require the guild's configured minimum rank
  (default: officer). Every deposit and withdrawal executes in a single atomic ledger
  transaction with an idempotent key and produces a receipt number shown in `/guild vault log`
  (bounded to the latest 40 entries, newest first). Item commands accept multi-word names (such
  as `cave background 5`) and the vault dialog provides backpack and vault pickers. The last
  member cannot dissolve a guild while its vault still holds items.
- **Contributions:** `/guild contribute ITEM COUNT` or the picker gives items away for points.
  They are gone for good, in one transaction with a receipt. An item gives 10 points, and 10 more
  for every ten of rarity. A broken block gives 1 point and a harvested tree 5. Planting, buying and
  selling give nothing, since goods could be passed to and fro. Milestones are at 100, 1,000,
  5,000 and 20,000 points. The first contribution of a cycle ties a player to that guild until the
  cycle ends, from the moment it is sent.
- **Cycles:** an operator ends one with `/guild settle [CYCLE]`, needs `guild.settle`, and can
  repeat it without any effect. `/guild leaderboard [CYCLE]` ranks by points, then by who got
  there first, then by the older guild. Places 1, 2, 3 and 4 to 10 are worth 500, 300, 150 and 50
  gems for each member with 100 points of their own, if the guild has at least 1,000.
  `/guild claim [CYCLE]` pays once. Twelve ended cycles are kept. The numbers are Kelp's own.
- **Leadership invariant:** every non-empty guild has exactly one leader. If the leader leaves,
  the most senior remaining member (highest rank, then lowest account ID) becomes leader. When
  the last member leaves (with an empty vault), the guild is dissolved.

## Storage

Members, rights and the vault are in the record of guilds, the points in the record of the league,
both in `kelp.redb`. Items that enter or leave a vault, contributions and rewards are ledger
transactions with a key, and players are told once those are stored.

Points are counted in memory and written about every 30 seconds, not for every block. After a
crash they are counted again from the receipts of contributions, each once: the last 4,096 are
remembered by number, and all older ones are known to be counted. What a crash can cost is up to
30 seconds of points for blocks and trees. A contribution on its way when a cycle ends counts for
the next. If the note about a vault cannot be written, it is written again from the ledger.
