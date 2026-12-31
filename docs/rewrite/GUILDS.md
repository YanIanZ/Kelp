# Guilds

Part of R07. Guilds let players form persistent groups with ranks, invitations, leadership
transfer, and guild chat. `/guild`, or Guild in the Kelp menu, opens the guild pages. Needs
`KELP_QA_SOCIAL`.

| | |
|---|---|
| Overview | `/guild` or `/guild info` shows your guild or open invitations |
| Directory | `/guild list` lists all guilds ordered by member count |
| Create | `/guild create NAME` starts a guild (2 to 32 characters). Creator becomes leader |
| Invitations | `/guild invite NAME` (officers and leader), `/guild invites`, `/guild accept ID`, `/guild decline ID` |
| Roster | `/guild members`, `/guild rank NAME member\|officer`, `/guild kick NAME` |
| Leadership | `/guild transfer NAME` hands leadership to another member and steps down to officer |
| Leave & chat | `/guild leave`, `/guild chat TEXT` |

## Rules

- **Limits:** up to 256 guilds per server, 50 members per guild, and 32 open invitations per guild.
  Guild names are unique case-insensitively.
- **Invitations:** expire after 24 hours. Expired invitations are refused on accept and pruned.
  Ignored players do not receive an invitation notice.
- **Rights:** checked again on every command execution, never trusted from an older dialog page.
  Only officers and leaders can invite; only leaders can change ranks or transfer leadership;
  removing a member requires a strictly higher rank.
- **Leadership invariant:** every non-empty guild has exactly one leader. If the leader leaves,
  the most senior remaining member (highest rank, then lowest account ID) becomes leader. When
  the last member leaves, the guild is dissolved.

## Storage

All guilds are stored in a single `Document<Groups>` record (`kelp-groups`) in `kelp.redb`,
written beside the simulation. Players are notified only after the record is stored.
