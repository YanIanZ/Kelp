use super::{ItemCategory, ItemDefinition};
use crate::base::{schema::Schema, ComfortError, ComfortResult, DefId, ItemId, TileId};
use crate::text::normalize;
use comfort::prelude::{ItemDef, ItemRegistry, SlugId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

const SCHEMA: Schema = Schema {
    kind: "kelp-items",
    migrations: &[],
    max_bytes: 16 * 1024 * 1024,
};
const MAX_STACK: u16 = 9999;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemIssue {
    pub item: String,
    pub problem: String,
}
impl fmt::Display for ItemIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.item, self.problem)
    }
}

/// Immutable, validated set of definitions.
#[derive(Clone, Debug, Default)]
pub struct ItemCatalog {
    /// Changes whenever any definition changes.
    version: u64,
    items: BTreeMap<ItemId, ItemDefinition>,
    slugs: BTreeMap<DefId, ItemId>,
    // Direct index, because tile code looks blocks up constantly.
    tiles: Vec<Option<ItemId>>,
}

#[derive(Serialize, Deserialize)]
struct Document {
    items: Vec<ItemDefinition>,
}

/// First inconsistency within a single definition.
pub(super) fn check(i: &ItemDefinition) -> Option<String> {
    let name = i.name.trim();
    let why = if name.is_empty() || name != i.name || name.chars().count() > 64 {
        "name must have 1 to 64 characters without surrounding spaces"
    } else if i.max_stack == 0 || i.max_stack > MAX_STACK {
        "max_stack must be 1 to 9999"
    } else if i.durability == Some(0) {
        "durability must be positive"
    } else if i.max_stack > 1 && (i.durability.is_some() || i.equip.is_some()) {
        "durable and wearable items cannot stack"
    } else if (i.category == ItemCategory::Block) != i.block.is_some()
        && i.category != ItemCategory::Seed
    {
        "block properties and category disagree"
    } else if (i.block.is_some() || i.category == ItemCategory::Background)
        && i.id.get() > u64::from(u16::MAX)
    {
        "placeable items need an ID up to 65535"
    } else if (i.category == ItemCategory::Seed) != i.growth.is_some() {
        "growth and seed category disagree"
    } else if i.growth.as_ref().is_some_and(|g| g.ripens_after_ms == 0) {
        "growth time must be positive"
    } else if (i.category == ItemCategory::Consumable) != i.consume.is_some() {
        "consume effect and category disagree"
    } else if i.block.as_ref().is_some_and(|b| b.solid && b.platform) {
        "a block cannot be both solid and a platform"
    } else {
        return None;
    };
    Some(why.into())
}

impl ItemCatalog {
    /// Validates everything and reports every problem at once.
    pub fn new(items: impl IntoIterator<Item = ItemDefinition>) -> Result<Self, Vec<ItemIssue>> {
        let mut catalog = Self::default();
        let mut issues = Vec::new();
        for item in items {
            let mut issue = |problem: String| {
                issues.push(ItemIssue {
                    item: item.slug.to_string(),
                    problem,
                })
            };
            if let Some(problem) = check(&item) {
                issue(problem);
            }
            if catalog.items.contains_key(&item.id) {
                issue(format!("duplicate ID {}", item.id));
            }
            if catalog.slugs.insert(item.slug.clone(), item.id).is_some() {
                issue("duplicate slug".into());
            }
            catalog.items.entry(item.id).or_insert(item);
        }
        for item in catalog.items.values() {
            let Some(tool) = item.block.as_ref().and_then(|b| b.tool.as_ref()) else {
                continue;
            };
            if !catalog
                .items
                .values()
                .any(|i| i.category == ItemCategory::Tool && i.has_tag(tool))
            {
                issues.push(ItemIssue {
                    item: item.slug.to_string(),
                    problem: format!("no tool has the tag '{tool}'"),
                });
            }
        }
        if !issues.is_empty() {
            return Err(issues);
        }
        let highest = catalog.items.values().filter_map(|i| i.tile()).max();
        catalog.tiles = vec![None; highest.map_or(0, |t| usize::from(t.0) + 1)];
        for item in catalog.items.values() {
            if let Some(tile) = item.tile() {
                catalog.tiles[usize::from(tile.0)] = Some(item.id);
            }
        }
        catalog.version = crate::base::num::fnv1a(
            &serde_json::to_vec(&catalog.items.values().collect::<Vec<_>>()).unwrap_or_default(),
        );
        Ok(catalog)
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self, Vec<ItemIssue>> {
        let document: Document = SCHEMA.decode(bytes).map_err(|e| {
            vec![ItemIssue {
                item: "document".into(),
                problem: e.message().into(),
            }]
        })?;
        Self::new(document.items)
    }
    pub fn to_json(&self) -> ComfortResult<Vec<u8>> {
        SCHEMA.encode(&Document {
            items: self.items.values().cloned().collect(),
        })
    }

    /// Checks references to definitions owned by other registries.
    pub fn check_references(
        &self,
        assets: &BTreeSet<String>,
        effects: &BTreeSet<DefId>,
        loot: &BTreeSet<DefId>,
    ) -> Vec<ItemIssue> {
        let mut issues = Vec::new();
        for i in self.items.values() {
            let missing = [
                i.asset
                    .as_ref()
                    .filter(|a| !assets.contains(*a))
                    .map(|a| format!("missing asset '{a}'")),
                i.consume
                    .as_ref()
                    .filter(|e| !effects.contains(*e))
                    .map(|e| format!("missing effect '{e}'")),
                i.growth
                    .as_ref()
                    .filter(|g| !loot.contains(&g.loot))
                    .map(|g| format!("missing loot table '{}'", g.loot)),
            ];
            issues.extend(missing.into_iter().flatten().map(|problem| ItemIssue {
                item: i.slug.to_string(),
                problem,
            }));
        }
        issues
    }

    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn get(&self, id: ItemId) -> Option<&ItemDefinition> {
        self.items.get(&id)
    }
    pub fn require(&self, id: ItemId) -> ComfortResult<&ItemDefinition> {
        self.get(id)
            .ok_or_else(|| ComfortError::not_found(format!("unknown {id}")))
    }
    pub fn by_slug(&self, slug: &str) -> Option<&ItemDefinition> {
        self.get(*self.slugs.get(slug)?)
    }
    /// Definition of a placed block.
    pub fn block(&self, tile: TileId) -> Option<&ItemDefinition> {
        self.get((*self.tiles.get(usize::from(tile.0))?)?)
    }
    /// Ascending by ID. Combine with iterator adapters to filter.
    pub fn iter(&self) -> impl Iterator<Item = &ItemDefinition> {
        self.items.values()
    }
    /// Case-insensitive match on name, slug or tag. Name prefixes come first.
    pub fn search(&self, query: &str) -> Vec<&ItemDefinition> {
        let query = normalize(query);
        if query.is_empty() {
            return self.iter().collect();
        }
        let mut hits: Vec<_> = self
            .iter()
            .filter_map(|i| {
                let name = normalize(&i.name);
                let rank = if name == query {
                    0
                } else if name.starts_with(&query) {
                    1
                } else if name.contains(&query) || i.slug.as_str().contains(&query) {
                    2
                } else if i.tags.iter().any(|t| *t == query) {
                    3
                } else {
                    return None;
                };
                Some((rank, i))
            })
            .collect();
        hits.sort_by_key(|(rank, i)| (*rank, i.id));
        hits.into_iter().map(|(_, i)| i).collect()
    }

    /// Registers every definition with a Comfort engine.
    pub fn register(&self, registry: &mut ItemRegistry) -> ComfortResult<()> {
        self.iter().try_for_each(|i| {
            registry.register(ItemDef {
                id: i.id,
                slug: SlugId::parse(i.slug.as_str())?,
                display_name: i.name.clone(),
                max_stack: i.max_stack,
                tradeable: i.tradable,
                placeable_solid: i.block.as_ref().is_some_and(|b| b.solid),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{EquipSlot, ItemBuilder};
    use super::*;

    #[test]
    fn reports_all_problems_and_searches() {
        let ok = |id, slug: &str, name: &str| ItemBuilder::new(id, slug, name).build().unwrap();
        let mut zero = ok(5, "zero", "Zero");
        zero.max_stack = 0;
        let mut needs = ItemBuilder::new(6, "needs", "Needs")
            .solid_block(3)
            .build()
            .unwrap();
        needs.block.as_mut().unwrap().tool = Some("pickaxe".into());
        let issues = ItemCatalog::new([ok(1, "a", "A"), ok(1, "a", "B"), zero, needs]).unwrap_err();
        assert_eq!(issues.len(), 4, "{issues:?}");

        let c = ItemCatalog::new([
            ok(1, "sea-glass", "Sea Glass"),
            ok(2, "glass", "Glass"),
            ItemBuilder::new(3, "x", "Bottle")
                .tag("glass")
                .build()
                .unwrap(),
            ItemBuilder::new(4, "rock", "Rock")
                .solid_block(4)
                .build()
                .unwrap(),
        ])
        .unwrap();
        let hits = |q| c.search(q).iter().map(|i| i.id.get()).collect::<Vec<_>>();
        assert_eq!((hits(" GLASS "), hits("zz")), (vec![2, 1, 3], vec![]));
        assert_eq!(c.block(TileId(4)).unwrap().name, "Rock");
        assert!(c.block(TileId(1)).is_none() && c.block(TileId(999)).is_none());
        let again = ItemCatalog::from_json(&c.to_json().unwrap()).unwrap();
        assert_eq!(again.version(), c.version());
        let mut registry = ItemRegistry::new();
        c.register(&mut registry).unwrap();
        assert!(registry.get_by_slug("rock").unwrap().placeable_solid);
        assert!(ItemBuilder::new(9, "hat", "Hat")
            .clothing(EquipSlot::Head)
            .stack(5)
            .build()
            .is_err());
        assert!(ItemBuilder::new(0, "x", "X").build().is_err());
        assert!(ItemBuilder::new(70_000, "x", "X")
            .solid_block(1)
            .build()
            .is_err());
    }
}
