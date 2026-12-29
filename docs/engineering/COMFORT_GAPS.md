# What Kelp uses from Comfort, and what is missing

Pin: 566315e. Nothing in Comfort was changed.

| Area | Used from Comfort | Kelp adds |
|---|---|---|
| Storage | `KeyValueStore`, `WalStorage`, PostgreSQL adapter | One journal for money, items, tiles and rights |
| Sessions | Admission tickets, `AuthGuardVault`, session IDs | Mapping to connection slots |
| Rate limits, connection protection | `ShieldEngine` before every packet | Per-account limits for commands and chat |
| Simulation, anti-cheat | Engine movement, collision and tick | Reach, occupancy and rights of edits |
| Shutdown | `ComfortEngine::shutdown` | Folding the journal first |
| Passwords | `PasswordVault` | |

## Missing capabilities

1. Writing several keys at once. `put_cas` covers one key, so an auction stores its
   intent before the payment instead.
2. `list_keys` does not say when its result was cut off. Kelp refuses at
   10,000, except for the journal, which it reads by number.
3. Ownership lists with roles, single rights and an audit log.
4. Counters for game events. Kelp prints its own at shutdown. An exporter is missing.
5. The ENet adapter does not speak the client's variant, so Kelp keeps its helper
   process.
6. The ledger knows money but no items, so it cannot settle an exchange.

These are notes for Comfort's owners, not requests to change it now.
