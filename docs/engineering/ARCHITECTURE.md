# Foundation architecture

Developer toolkit inside the `kelp-server` crate. For the running QA server see
[the root document](../../ARCHITECTURE.md). For usage see [the handbook](../HANDBOOK.md).

## Status in one sentence

The toolkit is complete enough to build and test gameplay offline. The live QA
listener uses it only on opt-in paths for dialogs, terrain and storage.

## Layers

A module may use modules in its own row or below, not above.

| Layer | Modules |
|---|---|
| Tools | `devtools`, `testing` |
| Boundaries | `storage`, `integrations`, `security` |
| Gameplay | `gameplay`, `social` |
| Systems | `dialogs`, `commands`, `messages`, `players`, `economy`, `inventory`, `worlds`, `entities`, `effects`, `events`, `items`, `permissions` |
| Language | `text` |
| Core | `base` |
| Framework | Comfort at the pinned revision |

`players` and `messages` know each other's data types because a recipient is a
connected player. `testing` is part of the library so that tests, examples and
tools share the same fixtures.

## Decisions

| Decision | Reason |
|---|---|
| Comfort's IDs, errors, item type and bounding box are re-exported | A conversion layer between identical types would only add mistakes. |
| One crate | Modules compile in seconds and share types. Split when a second binary needs a part. |
| The core module is called `base` | `core` would shadow the standard library's crate. |
| Value changes go through `Economy::prepare`, a journal entry and `commit` | One durable write covers money and items. Containers cannot be changed elsewhere, or a crash could keep one half of a movement. |
| Tiles are 8 bytes in one dense array, rare data in a map | No allocation per tile. See [measurements](../reports/PERFORMANCE_BASELINE.md) for the comparison with chunks. |
| Dialog and event state is generic over a server type | Server context never has to be serialized into something a client could return. |
| Schedules hold data instead of closures | Tasks can be listed, tested and later persisted. |
| Generator noise avoids trigonometry | Library functions such as `sin` differ between platforms, basic IEEE operations do not. |
| Definitions are plain JSON with a kind and version | `Schema` applies migrations. All versions are 1 today. |

## Boundary to Comfort

| Need | Used from Comfort | Kelp's part |
|---|---|---|
| Live players, movement checks, interest | `EngineState`, `Integrity` | `integrations::comfort_world` publishes tiles |
| Durability | `KeyValueStore`, `WalStorage` | Key layout, journal, checkpoints |
| Spatial index | `SpatialInterestGrid` | Entity slots mapped to its `PlayerId` keys |
| Commands, dialogs, events, quests | Not used | Comfort's versions have untyped arguments, four widgets, a fixed event list and single-counter quests |
| Ledger | Not used by `economy` | It handles one currency and no items, so an exchange could not be atomic |

Requests for Comfort, each with a working substitute in Kelp:

1. A spatial index with a generic key.
2. World size per world instead of per engine.
3. A batch write in `KeyValueStore`, which would make the journal unnecessary for
   changes that also touch a world or player.

## Known design limits

- Worlds, players and the economy commit separately. Actions across them must be
  ordered so that a crash loses rather than duplicates.
- A crash during a checkpoint can leave old journal entries behind. They are
  ignored, but nothing deletes them.
- `Economy` is one in-memory value with one writer. Sharding needs a new design.
- Used transaction keys are kept in memory forever.
- `Entry::Items` selects stacks by item. Trading one specific item with its own
  metadata needs an entry that names a slot.
