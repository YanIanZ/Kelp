# Utility coverage

Where to find the types named in the project brief. States and gaps are in the
[utility matrix](../engineering/UTILITY_MATRIX.md). Some names were merged when a
separate type would only have forwarded calls.

| Requested | Implemented as |
|---|---|
| Typed IDs including `TileId`, `EntityId`, `EventId` | `base::ids`, Comfort IDs re-exported |
| `TextBuilder`, `RichText`, `TextStyle`, `TextColor` | `text::RichText` builds itself, `TextStyle`, `TextColor` |
| `TextTemplate`, `TextFormatter` | `text::TextTemplate`, functions in `text::format` |
| `TextValidator`, `TextSanitizer` | `text::TextRules`, `text::sanitize` |
| `DialogBuilder`, `DialogComponent`, `DialogTheme` | `DialogBuilder`, `Component`, `DialogTheme` |
| `DialogLayout`, `DialogTemplate` | Row, column, grid, section and tab components, functions used with `include` |
| `DialogRegistry`, `DialogRouter`, `DialogRenderer` | `DialogRegistry`, `DialogRouter`, trait `Renderer` with 4 implementations |
| `DialogSession`, `DialogContext`, `DialogHistory` | `DialogSessions<S>`: `S` is the context, history is its stack |
| `DialogResponse`, `DialogAction`, `DialogValidator` | `DialogResponse`, `Submission`, checks in `build` and `respond` |
| `DialogPreview` | `dev dialog-preview` |
| `send_to_player`, `_world`, `_nearby`, `_all`, `_group`, `_except`, `_permission` | `Outbox::send` with an `Audience` |
| `ItemRegistry`, `ItemCatalog`, `ItemLoader`, `ItemSearch`, `ItemFilter`, `ItemValidator`, `ItemVersion` | `ItemCatalog`, iterator adapters for filters |
| `ItemBehavior` | Not implemented |
| `InventoryBuilder`, `InventoryView`, `InventorySnapshot` | `Container` and its constructors, `InventoryTransaction::view`, serialization |
| `ItemReservation` | `reserve`, `release`, `consume` |
| `can_remove`, `preview`, `rollback` | `Container::contains`, `InventoryTransaction::view`, dropping the transaction |
| `WorldBuilder`, `WorldRegistry`, `WorldLoader`, `WorldSaver` | `World::new` or `WorldGenerator`, `WorldManager`, `storage::Repository` |
| `WorldFlags`, `WorldMetadata`, `WorldBounds` | `WorldSettings`, accessors of `World`, `Dimensions` |
| `TileView`, `TileQuery`, `TileIterator`, `TileEditor` | Methods of `TileGrid`, `editing::Editor` |
| Generators for terrain, biomes, caves, ore, liquids, vegetation, structures, spawn | One `GenerationStage` each |
| `PlayerBuilder`, `PlayerRegistry`, `PlayerSession` | `PlayerSnapshot::new`, `PlayerManager` |
| `EffectBuilder`, `EffectScheduler`, `SoundBuilder`, `WeatherBuilder` | Methods of the definitions, `ActiveEffects::expire` |
| `CommandParser`, `CommandMiddleware`, `CommandResult` | `commands::tokenize`, `Commands::middleware`, `ComfortResult<RichText>` |
| `Ledger`, `LedgerEntry`, `TransactionManager`, `Escrow` | `Economy`, `Entry`, `JournalEntry`, `open_escrow`, `close_escrow` |
| `Price`, `Cost`, `Reward` | `Bundle` |
| `AchievementBuilder`, `EventBuilder`, `RewardBuilder` | `QuestBuilder::achievement`, `GameEvent::new`, `Bundle` |
