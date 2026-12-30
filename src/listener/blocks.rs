//! Building blocks beyond dirt and rock. Numbers, names and kinds were read from the item
//! file of client 5.63 (version 27). [`read`] compares the names again at start.
use crate::items::{ItemBuilder, ItemCategory, ItemDefinition};
use comfort::prelude::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Stops players.
    Solid,
    /// Stands in front, but players walk through it.
    Decor,
    /// Players can stand on it and jump through it.
    Platform,
    /// Fills the background, behind any other block.
    Wall,
}
use Kind::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Block {
    pub id: u16,
    pub key: &'static str,
    /// Exactly as in the item file.
    pub name: &'static str,
    pub kind: Kind,
    /// Test credits for a pack of [`PACK`].
    pub price: u8,
}
pub(super) const PACK: u8 = 10;

const fn b(id: u16, key: &'static str, name: &'static str, kind: Kind, price: u8) -> Block {
    Block {
        id,
        key,
        name,
        kind,
        price,
    }
}

/// In the order of the item file, which [`read`] relies on.
#[rustfmt::skip]
pub(super) const BLOCKS: [Block; 47] = [
    b(14, "cave_background", "Cave Background", Wall, 3),
    b(16, "grass", "Grass", Decor, 3),
    b(22, "daisy", "Daisy", Decor, 3),
    b(52, "wooden_background", "Wooden Background", Wall, 3),
    b(54, "window", "Window", Wall, 5),
    b(56, "glass_pane", "Glass Pane", Wall, 5),
    b(58, "wooden_window", "Wooden Window", Wall, 5),
    b(100, "wood_block", "Wood Block", Solid, 5),
    b(102, "wooden_platform", "Wooden Platform", Platform, 5),
    b(104, "rock_background", "Rock Background", Wall, 3),
    b(116, "bricks", "Bricks", Solid, 5),
    b(118, "brick_background", "Brick Background", Wall, 3),
    b(164, "grey_block", "Grey Block", Solid, 6),
    b(166, "black_block", "Black Block", Solid, 6),
    b(168, "white_block", "White Block", Solid, 6),
    b(170, "red_block", "Red Block", Solid, 6),
    b(172, "orange_block", "Orange Block", Solid, 6),
    b(174, "yellow_block", "Yellow Block", Solid, 6),
    b(176, "green_block", "Green Block", Solid, 6),
    b(178, "aqua_block", "Aqua Block", Solid, 6),
    b(180, "blue_block", "Blue Block", Solid, 6),
    b(182, "purple_block", "Purple Block", Solid, 6),
    b(184, "brown_block", "Brown Block", Solid, 6),
    b(186, "steel_block", "Steel Block", Solid, 10),
    b(188, "poppy", "Poppy", Decor, 3),
    b(190, "rose", "Rose", Decor, 3),
    b(192, "bush", "Bush", Decor, 3),
    b(198, "flowery_wallpaper", "Flowery Wallpaper", Wall, 5),
    b(200, "stripey_wallpaper", "Stripey Wallpaper", Wall, 5),
    b(222, "wooden_table", "Wooden Table", Platform, 5),
    b(260, "golden_block", "Golden Block", Solid, 15),
    b(262, "crystal_block", "Crystal Block", Solid, 15),
    b(282, "polka_dot_block", "Polka Dot Block", Solid, 8),
    b(284, "checker_wallpaper", "Checker Wallpaper", Wall, 5),
    b(308, "rainbow_block", "Rainbow Block", Solid, 10),
    b(322, "high_tech_wall", "High Tech Wall", Wall, 8),
    b(324, "high_tech_block", "High Tech Block", Solid, 10),
    b(332, "sandstone", "Sandstone", Solid, 5),
    b(336, "stone_wall", "Stone Wall", Solid, 5),
    b(358, "cloudstone_block", "Cloudstone Block", Solid, 8),
    b(360, "dreamstone_block", "Dreamstone Block", Solid, 8),
    b(376, "super_crate_box", "Super Crate Box", Solid, 5),
    b(378, "amber_glass", "Amber Glass", Wall, 5),
    b(380, "lava_rock", "Lava Rock", Solid, 5),
    b(432, "blue_star_wallpaper", "Blue Star Wallpaper", Wall, 5),
    b(434, "sandstone_wall", "Sandstone Wall", Wall, 3),
    b(442, "sand", "Sand", Solid, 5),
];

pub(super) fn find(raw: u32) -> Option<&'static Block> {
    let at = BLOCKS.binary_search_by_key(&raw, |b| b.id.into()).ok()?;
    Some(&BLOCKS[at])
}

/// Name of anything a player can hold or meet in a world.
pub(super) fn name(raw: u32) -> Option<&'static str> {
    Some(match raw {
        0 => "Air",
        2 => "Dirt",
        4 => "Lava",
        6 => "EXIT",
        8 => "Bedrock",
        10 => "Rock",
        18 => "Fist",
        32 => "Wrench",
        _ => find(raw)?.name,
    })
}

impl Block {
    pub fn definition(&self) -> ComfortResult<ItemDefinition> {
        let new = ItemBuilder::new(self.id.into(), self.key, self.name);
        let new = match self.kind {
            Wall => new.category(ItemCategory::Background),
            kind => new.solid_block(1).with(|i| {
                if let Some(block) = &mut i.block {
                    block.solid = kind == Solid;
                    block.platform = kind == Platform;
                }
            }),
        };
        new.stack(super::ledger::CAPACITY as u16).build()
    }

    /// The tile with this block in it, or None if its layer is taken.
    pub fn placed(&self, tile: TileCell) -> Option<TileCell> {
        let flags = match self.kind {
            Wall => {
                return (tile.bg_raw == 0).then_some(TileCell {
                    bg_raw: self.id,
                    ..tile
                })
            }
            Solid => TileFlags::SOLID,
            Platform => TileFlags::PLATFORM,
            Decor => TileFlags::NONE,
        };
        (tile.fg_raw == 0).then_some(TileCell {
            fg_raw: self.id.into(),
            flags,
            ..tile
        })
    }
}

/// How much one punch does, in the unit of the item file.
pub(super) const PUNCH: u8 = 6;

/// What an item file says about breaking a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Toughness {
    pub punches: u8,
    /// Seconds after the last punch until the block is whole again.
    pub heals_after: u8,
}

/// Checks that an item file calls every block by the name it has here, and reads how tough
/// they are. With another file the client would show something else than the server means.
pub(super) fn read(file: &[u8]) -> ComfortResult<BTreeMap<u32, Toughness>> {
    const KEY: &[u8; 16] = b"PBG892FXX982ABC*";
    let soil = [(2, "Dirt"), (10, "Rock")];
    let all = soil
        .into_iter()
        .chain(BLOCKS.iter().map(|b| (b.id, b.name)));
    let mut rest = file;
    let mut tough = BTreeMap::new();
    for (number, label) in all {
        // Number, four bytes of properties, length and the scrambled name.
        let name: Vec<u8> = label
            .bytes()
            .enumerate()
            .map(|(i, c)| c ^ KEY[(i + usize::from(number)) % KEY.len()])
            .collect();
        let (id, length) = (u32::from(number).to_le_bytes(), name.len());
        let found = rest.windows(10 + length).position(|w| {
            w[..4] == id && w[8..10] == (length as u16).to_le_bytes() && w[10..] == name
        });
        let bad = |what: &str| {
            ComfortError::config(format!(
                "KELP_QA_BLOCKS: item {number} {what} {label} in KELP_QA_ITEMS"
            ))
        };
        rest = &rest[found.ok_or_else(|| bad("is not"))? + 10 + length..];
        // Texture, its hash, and ten bytes about its look and kind come before the damage.
        let texture = rest.get(..2).map(|t| u16::from_le_bytes([t[0], t[1]]));
        let at = 2 + usize::from(texture.unwrap_or(0)) + 14;
        let fields = rest
            .get(at..at + 5)
            .ok_or_else(|| bad("is cut off after"))?;
        let heals = i32::from_le_bytes([fields[1], fields[2], fields[3], fields[4]]);
        if fields[0] < PUNCH || !(1..=60).contains(&heals) {
            return Err(bad("has no usable strength as"));
        }
        let toughness = Toughness {
            punches: fields[0] / PUNCH,
            heals_after: heals as u8,
        };
        tough.insert(number.into(), toughness);
    }
    Ok(tough)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sorted_and_every_block_fits_its_layer() {
        assert!(BLOCKS.windows(2).all(|w| w[0].id < w[1].id));
        let rock = TileCell::solid(ItemId::new(10).unwrap());
        for block in &BLOCKS {
            let item = block.definition().unwrap();
            assert_eq!(item.tile().map(|t| t.0), Some(block.id));
            assert_eq!(find(block.id.into()), Some(block));
            let cell = block.placed(TileCell::AIR).unwrap();
            assert_eq!(cell.is_solid(), block.kind == Solid, "{}", block.name);
            assert!(block.placed(cell).is_none());
            // A wall goes behind a block and leaves it as it is.
            let behind = block.placed(rock);
            assert_eq!(behind.is_some(), block.kind == Wall);
            assert!(behind.is_none_or(|c| (c.fg_raw, c.flags) == (10, rock.flags)));
        }
        assert!(find(2).is_none() && find(15).is_none());
    }

    #[test]
    fn another_item_file_is_refused() {
        assert!(read(&[7; 4096]).is_err() && read(&[]).is_err());
    }
}
