//! Original development fixtures shared by tests, examples and developer tools.
//! Nothing here is production content.
use crate::base::{AccountId, CurrencyId, DefId, ItemId, PlayerId, SessionId, TileId};
use crate::economy::{Currency, CurrencyRegistry};
use crate::items::{
    EquipSlot, Growth, ItemBuilder, ItemCatalog, ItemCategory, ItemDefinition, Rarity,
};
use crate::worlds::generation::StructureRule;

pub fn item(id: u64) -> ItemId {
    ItemId::new(id).expect("nonzero fixture ID")
}
pub fn account(id: u64) -> AccountId {
    AccountId::new(id).expect("nonzero fixture ID")
}
pub fn player(id: u64) -> PlayerId {
    PlayerId::new(id).expect("nonzero fixture ID")
}
pub fn session(id: u64) -> SessionId {
    SessionId::new(id).expect("nonzero fixture ID")
}
pub fn def(id: &str) -> DefId {
    DefId::parse(id).expect("valid fixture slug")
}
/// Fixture currency.
pub fn pearl() -> CurrencyId {
    CurrencyId::parse("pearl").expect("valid fixture slug")
}

pub fn currencies() -> CurrencyRegistry {
    let mut registry = CurrencyRegistry::default();
    registry
        .register(Currency {
            id: pearl(),
            name: "Pearl".into(),
            symbol: "P".into(),
            decimals: 0,
            max_balance: 1_000_000_000,
            transferable: true,
        })
        .expect("valid fixture");
    registry
}

pub const PICKAXE: u64 = 1101;
pub const SHELL_HELMET: u64 = 1102;
pub const KELP_SEED: u64 = 1103;
pub const KELP_WRAP: u64 = 1104;
pub const DRIFTWOOD: u64 = 1105;

/// Every block of [`crate::worlds::generation::Palette::development`] plus one
/// item of each category.
pub fn items() -> ItemCatalog {
    let block =
        |id, slug: &str, name: &str, hits| ItemBuilder::new(id, slug, name).solid_block(hits);
    let decor = |id, slug: &str, name: &str| {
        block(id, slug, name, 2).with(|i| i.block.as_mut().expect("block").solid = false)
    };
    let mined =
        |b: ItemBuilder| b.with(|i| i.block.as_mut().expect("block").tool = Some("pickaxe".into()));
    let all = [
        block(2, "soil", "Soil", 3),
        decor(6, "exit", "Exit").with(|i| {
            let b = i.block.as_mut().expect("block");
            (b.hits, b.interactive) = (0, true);
        }),
        block(8, "bedrock", "Bedrock", 0),
        block(10, "rock", "Rock", 6),
        ItemBuilder::new(14, "cave-wall", "Cave Wall").category(ItemCategory::Background),
        block(1001, "meadow-turf", "Meadow Turf", 3),
        block(1002, "beach-sand", "Beach Sand", 2),
        block(1003, "packed-snow", "Packed Snow", 2),
        block(1004, "tidal-mud", "Tidal Mud", 3),
        block(1005, "vent-ash", "Vent Ash", 3),
        decor(1010, "trunk", "Trunk"),
        decor(1011, "leaves", "Leaves"),
        decor(1012, "shrub", "Shrub"),
        decor(1013, "sea-aster", "Sea Aster"),
        decor(1014, "dune-poppy", "Dune Poppy"),
        decor(1015, "cactus", "Cactus"),
        decor(1016, "boulder", "Boulder"),
        mined(block(1020, "copper-ore", "Copper Ore", 7)),
        mined(block(1021, "iron-ore", "Iron Ore", 8).rarity(Rarity::Uncommon)),
        mined(block(1022, "sulfur-ore", "Sulfur Ore", 7).rarity(Rarity::Uncommon)),
        mined(block(1023, "abyss-gem", "Abyss Gem", 12).rarity(Rarity::Rare)),
        block(1030, "plank", "Plank", 4),
        decor(1031, "lantern", "Lantern"),
        ItemBuilder::new(PICKAXE, "coral-pick", "Coral Pick")
            .tool(250)
            .tag("pickaxe"),
        ItemBuilder::new(SHELL_HELMET, "shell-helmet", "Shell Helmet").clothing(EquipSlot::Head),
        ItemBuilder::new(KELP_SEED, "kelp-seed", "Kelp Seed").with(|i| {
            i.category = ItemCategory::Seed;
            i.growth = Some(Growth {
                ripens_after_ms: 60_000,
                loot: def("kelp-harvest"),
            });
        }),
        ItemBuilder::new(KELP_WRAP, "kelp-wrap", "Kelp Wrap").with(|i| {
            i.category = ItemCategory::Consumable;
            i.consume = Some(def("swift"));
        }),
        ItemBuilder::new(DRIFTWOOD, "driftwood", "Driftwood"),
    ];
    let all: Vec<ItemDefinition> = all
        .into_iter()
        .map(|b| b.build().expect("valid fixture"))
        .collect();
    ItemCatalog::new(all).expect("valid fixture catalog")
}

/// Preview colors for the fixture blocks.
pub fn color(tile: TileId) -> Option<[u8; 3]> {
    Some(match tile.0 {
        2 => [134, 92, 58],
        6 => [240, 240, 240],
        8 => [30, 30, 36],
        10 => [112, 114, 122],
        14 => [96, 78, 66],
        1001 => [92, 172, 72],
        1002 => [226, 204, 142],
        1003 => [240, 246, 250],
        1004 => [84, 88, 60],
        1005 => [72, 62, 66],
        1010 => [96, 64, 38],
        1011 => [48, 122, 52],
        1012 => [70, 146, 60],
        1013 => [178, 120, 220],
        1014 => [226, 84, 64],
        1015 => [60, 140, 80],
        1016 => [140, 140, 146],
        1020 => [206, 122, 66],
        1021 => [196, 176, 164],
        1022 => [228, 214, 60],
        1023 => [60, 226, 216],
        1030 => [176, 128, 78],
        1031 => [255, 214, 110],
        _ => return None,
    })
}

/// A hut in two variants and a buried store room.
pub fn structures() -> Vec<StructureRule> {
    let rows = |r: &[&str]| r.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let hut = StructureRule {
        name: "beach-hut".into(),
        variants: vec![
            rows(&[
                "  ###  ", " ##### ", "#.....#", "...L..#", "......#", "#######",
            ]),
            rows(&[" ##### ", "#..L..#", ".......", ".......", "#######"]),
        ],
        solid: [('#', TileId(1030))].into(),
        decor: [('L', TileId(1031))].into(),
        weight: 3,
        rate: 3,
        max: 3,
        spacing: 6,
        slope: 2,
        underground: false,
        biomes: Vec::new(),
        mirror: true,
        protected: false,
    };
    let vault = StructureRule {
        name: "store-room".into(),
        variants: vec![rows(&["#######", "#..L..#", "#.....#", "#######"])],
        weight: 1,
        rate: 2,
        max: 2,
        underground: true,
        ..hut.clone()
    };
    vec![hut, vault]
}

/// One definition of each gameplay type, linked to each other.
pub fn content() -> crate::base::ComfortResult<crate::gameplay::ContentPack> {
    use crate::base::Probability;
    use crate::economy::Bundle;
    use crate::gameplay::*;
    let give = |id, n| Bundle::default().item(item(id), n);
    Ok(ContentPack {
        loot: vec![
            LootTableBuilder::new("kelp-harvest")
                .item(1, item(KELP_WRAP), 1, 3)
                .bonus(Probability::percent(50), item(KELP_SEED), 1)
                .build()?,
            LootTableBuilder::new("shore")
                .item(6, item(DRIFTWOOD), 1, 2)
                .item(1, item(1020), 1, 1)
                .nothing(3)
                .build()?,
        ],
        recipes: vec![RecipeBuilder::new("plank")
            .cost(give(DRIFTWOOD, 1))
            .output(give(1030, 4))
            .experience(5)
            .build()?],
        quests: vec![
            QuestBuilder::new("first-dig", "First Dig")
                .objective("turf", "Break 3 turf", Goal::Break(item(1001)), 3)
                .reward(Bundle::default().money(&pearl(), 25))
                .build()?,
            QuestBuilder::achievement("rock-breaker", "Rock Breaker")
                .objective("rock", "Break 100 rock", Goal::Break(item(10)), 100)
                .build()?,
        ],
        dialogues: vec![DialogueTreeBuilder::new("elder")
            .say("hello", "The tide leaves gifts for those who dig.")
            .act("I will dig.", "start:first-dig")
            .answer("Who are you?", "who")
            .say("who", "I count the waves.")
            .answer("I see.", "hello")
            .build()?],
        npcs: vec![NpcBuilder::new("elder", "Reef Elder")
            .dialogue(def("elder"))
            .quest(def("first-dig"))
            .icon(item(SHELL_HELMET))
            .build()?],
        events: vec![GameEvent::new("low-tide", "Low Tide", 0, 86_400_000)?.experience(150)],
    })
}

/// All optional generation features, using fixture blocks.
pub fn features() -> crate::worlds::generation::FeatureConfig {
    use crate::worlds::generation::*;
    let decor = |tile, on, percent| CaveDecorRule {
        tile: TileId(tile),
        on,
        percent,
        depth: (5, 400),
    };
    FeatureConfig {
        landscape: None,
        strata: vec![StrataRule {
            tile: TileId(1005),
            rows: (70, 78),
            wobble: 3,
        }],
        dungeon: Some(DungeonConfig {
            rooms: 4,
            wall: TileId(1030),
            background: TileId(14),
            centerpiece: Some(TileId(1031)),
            min_depth: 6,
            protected: true,
        }),
        sky_islands: Some(SkyIslandConfig {
            rate: 2,
            width: (8, 16),
            clearance: 8,
        }),
        cave_decor: vec![
            decor(1016, CaveSurface::Floor, 8),
            decor(1012, CaveSurface::Ceiling, 6),
        ],
    }
}
