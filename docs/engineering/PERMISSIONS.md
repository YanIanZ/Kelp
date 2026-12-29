# World rights

Always on. `KELP_QA_PERMISSIONS` accepts `toolkit` for existing scripts and refuses any
other value, so that protection cannot be switched off by mistake.

## Roles

| Right | Visitor | Builder | Administrator | Co-owner | Owner |
|---|---|---|---|---|---|
| `place`, `break`, `modify`, `interact` | | Yes | Yes | Yes | Yes |
| `access`: roles and rights of weaker members | | | Yes | Yes | Yes |
| `locks`: open or lock the world | | | Yes | Yes | Yes |
| `settings`: player limit, listing | | | | Yes | Yes |
| `transfer` | | | | | Yes |

An owner or manager can add or take single rights per member. `/help world` lists the
commands, for example `/world role NAME builder` and `/world deny NAME break`.

## Rules

- The first visitor of a private world owns it, also in worlds from before rights were
  enforced. Visitors who used to build there need a role now. KELP, REEF and other worlds without an
  owner stay open for building, and nobody can manage them.
- Nobody changes a member of their own or a higher role, themselves included, or
  hands out a role or right containing something they lack. Taking a right away and
  letting a friend return it therefore fails.
- Taking a member off the list counts as giving them the rights of an open world. So
  a visitor cannot leave the list to get around their role, and an administrator
  without `break` cannot free someone else from the same limit.
- A transfer needs the owner's offer and the new owner's consent within a minute. The
  previous owner keeps nothing.
- The client only names what it wants. The account comes from the connection, the
  world from the engine, the rights from the ledger.
- Rights are checked under the same lock that commits the edit. A revoked right is
  gone for the next action, and two managers cannot act on stale state.

## Storage and audit

A change is one journal entry holding the new list, the settings and an audit record
with number, time, actor and change. All or none of it survives a crash. Each world
keeps the last 256 records. Numbers show if older ones were dropped. Read them with
`/world log` or `dev ledger-inspect`. Refused edits are counted, not logged one by one.

## Prepared, not reachable by players

- Areas: `World::set_region` gives a rectangle its own list, which replaces the
  world's inside it, except for the owner. `check_action` already honors it. There is
  no command and no lock item, because lock items need verified item IDs.
- Hierarchy is owner, area, world. Areas cannot be nested.
- `interact` has no effect yet, since the listener has no protected objects.
- `modify` covers background-only changes, which no supported item makes.
- World bans exist in the list and refuse entry, but no command sets them. Account bans
  are something else, see `/ban` in [LISTENER.md](../LISTENER.md).
