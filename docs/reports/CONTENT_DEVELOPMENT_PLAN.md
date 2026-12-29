# Content development plan

Content should start after step 2, because until then players cannot see it.

| Step | Work | Done when |
|---|---|---|
| 1 | Connect the listener as listed in the [progress file](../engineering/FOUNDATION_PROGRESS.md) | A stock client opens a toolkit dialog and enters a generated world |
| 2 | Persist worlds and the economy for the QA server | Items and terrain agree after `kill -9` |
| 3 | Choose item numbers. Fixtures use 1001 to 1105, the client catalog has its own | One table maps every definition to authorized client art |
| 4 | First vertical slice: one world, 20 items, 5 recipes, 3 quests, 1 NPC | `ContentPack::check` is empty and testers finish it without help |
| 5 | Trading between players | Trade test under contention and disconnects |
| 6 | Expand by data files, not code | A designer adds a quest without a Rust change |

Rules for content:

- Only original or licensed assets. The asset manifest requires a license field.
- Every file passes `ContentPack::check` and `ItemCatalog::check_references` in CI.
- IDs are never reused after release.
- Changes to generated terrain increase `GENERATOR_VERSION`.

Decisions for the owner: numbering of items, whether existing QA balances carry
over, names and count of currencies, and the target group for the first test.
