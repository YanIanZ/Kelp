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
  (bounded to the latest 100 entries, newest first). Item commands accept multi-word names (such
  as `cave background 5`) and the vault dialog provides backpack and vault pickers. The last
  member cannot dissolve a guild while its vault still holds items.
- **Contributions:** members earn cycle points for their guild either by donating tradeable
  items (`/guild contribute ITEM COUNT` or via the backpack picker in the contributions dialog;
  items are permanently consumed in an atomic idempotent ledger transaction, 10 points per item)
  or through gameplay deeds (1 point per block broken, 2 points per tree harvested, 20 points
  per mission completed). Guilds unlock deterministic milestones at 100, 300, 600, and 1000
  points, and `/guild contribute` displays the top contributors in the guild. If a player leaves
  or is kicked from a guild during an active cycle, their contribution ability is frozen for the
  rest of that cycle so switching guilds cannot bypass per-cycle scoring rules.
- **Leadership invariant:** every non-empty guild has exactly one leader. If the leader leaves,
  the most senior remaining member (highest rank, then lowest account ID) becomes leader. When
  the last member leaves (with an empty vault), the guild is dissolved.

## Storage

Guild membership, vault withdrawal policy, persistent vault contents/log cache, and active cycle
contributions are stored in `Document<Groups>` (`kelp-groups`) and `Document<ActiveCycle>`
(`kelp-league`) in `kelp.redb`, written beside the simulation. Vault movements and item
contributions are committed atomically in the durable ledger (`kelp.redb`) first; on startup,
`Hub::load` reconciles any ledger vault or contribution receipts against `Groups` and
`ActiveCycle` so a crash between ledger commit and document save never loses items, receipts, or
points, and archiving old ledger receipts never empties the vault or its log. Players are
notified only after the write is committed.
