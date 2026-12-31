# Guilds

Part of R07. Guilds let players form persistent groups with ranks, invitations, leadership
transfer, guild chat, and a shared guild vault. `/guild`, or Guild in the Kelp menu, opens
the guild pages. Needs `KELP_QA_SOCIAL`.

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

## Rules

- **Limits:** up to 256 guilds per server, 100 members per guild, and 100 open invitations per
  guild. Guild names are unique case-insensitively.
- **Invitations:** expire after 24 hours. Expired invitations are refused on accept and pruned.
  Ignored players do not receive an invitation notice.
- **Notifications:** join, leave, kick, rank change, and leadership transfer notify all online
  guild members (respecting each member's ignore list).
- **Rights:** checked again on every command execution, never trusted from an older dialog page.
  Dialog action buttons embed the guild ID so a page opened in an older guild is refused after
  leaving or switching guilds. Only officers and leaders can invite; only leaders can change
  ranks, change vault withdrawal policy, or transfer leadership; removing a member requires a
  strictly higher rank.
- **Vault:** any guild member can deposit tradeable items (up to 20 distinct item slots, 200 per
  stack; tools cannot be deposited). Withdrawals require the guild's configured minimum rank
  (default: officer). Every deposit and withdrawal executes in a single atomic ledger
  transaction with an idempotent key and produces a receipt number shown in `/guild vault log`
  (bounded to the latest 100 entries). The last member cannot dissolve a guild while its vault
  still holds items.
- **Leadership invariant:** every non-empty guild has exactly one leader. If the leader leaves,
  the most senior remaining member (highest rank, then lowest account ID) becomes leader. When
  the last member leaves (with an empty vault), the guild is dissolved.

## Storage

Guild membership and vault withdrawal policy are stored in a single `Document<Groups>` record
(`kelp-groups`) in `kelp.redb`, written beside the simulation. Guild vault containers, item
stacks, and vault receipt logs are stored directly in the durable ledger (`kelp.redb`) in a
single atomic commit per item movement, so a crash cannot lose items or receipts between
separate records. Players are notified only after the write is committed.
