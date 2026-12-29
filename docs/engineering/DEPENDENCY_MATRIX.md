# Dependency matrix

| Crate | Version | Use | Note |
|---|---|---|---|
| comfort | git `e1d92ab` | Runtime, IDs, errors, storage, security | Published, not released, see [setup](../../COMFORT_INTEGRATION.md) |
| tokio | 1 | Listener, recovery tool | Already present |
| tokio-postgres | 0.7 | Optional account backend | Already present |
| serde, serde_json | 1 | Documents and snapshots | New direct dependency. Both were already compiled for Comfort, so nothing was added to the lock file besides the two edges |

Not added on purpose: an image library (previews write uncompressed PNG), a noise
library (output must never change with an update), a property test framework
(tests use the seeded generator) and an argument parser.

## Preparing for Comfort 1.5

On 2026-12-29 Kelp compiled without changes against commit 2f3a8af of the local,
unreleased branch `engineering/1.5-hypernet`, and the same 109 tests passed. This
was a scratch copy with default features. The native, PostgreSQL and Nemo suites
were not run against it, and the branch has moved on since. The pin is unchanged.

Before moving the pin, run the complete suite against the final revision and check
these assumptions, which the toolkit relies on:

- `TileFlags` bits 0 to 3 keep their meaning. Kelp uses bit 4.
- `put_cas` with version 0 creates only if the key is absent.
- Values up to 4 MiB are accepted, keys may contain `#` and `.`.
- `SpatialInterestGrid::query_observers` returns IDs from adjacent cells.
- `ComfortError::kind` keeps its categories.
