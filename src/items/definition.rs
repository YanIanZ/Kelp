use crate::base::{ComfortResult, DefId, ItemId, PermissionId, TileId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ItemCategory {
    Block,
    Background,
    Seed,
    Tool,
    Clothing,
    Consumable,
    #[default]
    Material,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Rarity {
    #[default]
    Common,
    Uncommon,
    Rare,
    Epic,
    Legendary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquipSlot {
    Head,
    Body,
    Legs,
    Feet,
    Hand,
    Back,
}

impl EquipSlot {
    pub const ALL: [Self; 6] = [
        Self::Head,
        Self::Body,
        Self::Legs,
        Self::Feet,
        Self::Hand,
        Self::Back,
    ];
}

/// Behaviour of an item once placed in a world.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockProperties {
    #[serde(default)]
    pub solid: bool,
    #[serde(default)]
    pub platform: bool,
    #[serde(default)]
    pub interactive: bool,
    #[serde(default)]
    pub hazard: bool,
    /// Hits needed to break. Zero means unbreakable.
    pub hits: u8,
    /// Tag a tool must carry to damage the block.
    #[serde(default)]
    pub tool: Option<String>,
}

/// Turns a planted item into a harvest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Growth {
    pub ripens_after_ms: u64,
    /// Loot table rolled at harvest.
    pub loot: DefId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemDefinition {
    pub id: ItemId,
    pub slug: DefId,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub category: ItemCategory,
    #[serde(default)]
    pub rarity: Rarity,
    #[serde(default)]
    pub tags: BTreeSet<String>,
    pub max_stack: u16,
    /// Uses before the item breaks. Such items never stack.
    #[serde(default)]
    pub durability: Option<u32>,
    #[serde(default)]
    pub weight: u32,
    #[serde(default = "yes")]
    pub tradable: bool,
    #[serde(default = "yes")]
    pub droppable: bool,
    #[serde(default)]
    pub block: Option<BlockProperties>,
    #[serde(default)]
    pub equip: Option<EquipSlot>,
    /// Effect applied when consumed.
    #[serde(default)]
    pub consume: Option<DefId>,
    #[serde(default)]
    pub growth: Option<Growth>,
    /// Permission needed to use or place the item.
    #[serde(default)]
    pub permission: Option<PermissionId>,
    #[serde(default)]
    pub asset: Option<String>,
    #[serde(default)]
    pub custom: BTreeMap<String, String>,
}

fn yes() -> bool {
    true
}

impl ItemDefinition {
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.contains(tag)
    }
    /// Tile number if the item can be placed.
    pub fn tile(&self) -> Option<TileId> {
        let placeable = self.block.is_some() || self.category == ItemCategory::Background;
        u16::try_from(self.id.get())
            .ok()
            .filter(|_| placeable)
            .map(TileId)
    }
}

/// ```
/// use kelp_server::items::{ItemBuilder, ItemCategory};
/// let shell = ItemBuilder::new(7, "shell", "Shell").stack(200).tag("beach").build()?;
/// assert_eq!(shell.category, ItemCategory::Material);
/// # Ok::<(), kelp_server::base::ComfortError>(())
/// ```
#[derive(Clone, Debug)]
pub struct ItemBuilder {
    id: u64,
    slug: String,
    item: ItemDefinition,
}

impl ItemBuilder {
    pub fn new(id: u64, slug: &str, name: &str) -> Self {
        let item = ItemDefinition {
            id: ItemId::from_raw_unchecked(id),
            slug: DefId::parse("unset").expect("literal slug"),
            name: name.into(),
            description: String::new(),
            category: ItemCategory::Material,
            rarity: Rarity::Common,
            tags: BTreeSet::new(),
            max_stack: 200,
            durability: None,
            weight: 0,
            tradable: true,
            droppable: true,
            block: None,
            equip: None,
            consume: None,
            growth: None,
            permission: None,
            asset: None,
            custom: BTreeMap::new(),
        };
        Self {
            id,
            slug: slug.into(),
            item,
        }
    }
    /// Edits any property without a dedicated method.
    pub fn with(mut self, edit: impl FnOnce(&mut ItemDefinition)) -> Self {
        edit(&mut self.item);
        self
    }
    pub fn category(self, category: ItemCategory) -> Self {
        self.with(|i| i.category = category)
    }
    pub fn rarity(self, rarity: Rarity) -> Self {
        self.with(|i| i.rarity = rarity)
    }
    pub fn stack(self, max: u16) -> Self {
        self.with(|i| i.max_stack = max)
    }
    pub fn tag(self, tag: &str) -> Self {
        self.with(|i| {
            i.tags.insert(tag.into());
        })
    }
    pub fn untradable(self) -> Self {
        self.with(|i| i.tradable = false)
    }
    /// Solid block with the given toughness.
    pub fn solid_block(self, hits: u8) -> Self {
        self.category(ItemCategory::Block).with(|i| {
            i.block = Some(BlockProperties {
                solid: true,
                platform: false,
                interactive: false,
                hazard: false,
                hits,
                tool: None,
            })
        })
    }
    pub fn tool(self, uses: u32) -> Self {
        self.category(ItemCategory::Tool).stack(1).with(|i| {
            i.durability = Some(uses);
            i.equip = Some(EquipSlot::Hand);
        })
    }
    pub fn clothing(self, slot: EquipSlot) -> Self {
        self.category(ItemCategory::Clothing)
            .stack(1)
            .with(|i| i.equip = Some(slot))
    }
    pub fn build(self) -> ComfortResult<ItemDefinition> {
        let mut item = self.item;
        item.slug = DefId::parse(&self.slug)?;
        item.id = ItemId::new(self.id)
            .ok_or_else(|| crate::base::ComfortError::validation("item ID must be nonzero"))?;
        super::catalog::check(&item).map_or(Ok(item), |why| {
            Err(crate::base::ComfortError::validation(why))
        })
    }
}
