//! Building blocks beyond dirt and rock. Numbers, names and kinds were read from the item
//! file of client 5.63 (version 27). [`read`] compares the names again at start.
use super::farm;
use crate::items::{ItemBuilder, ItemCategory, ItemDefinition};
use comfort::prelude::*;
use std::borrow::Cow;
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
pub(super) fn name(raw: u32) -> Option<Cow<'static, str>> {
    if is_seed(raw) {
        return name(raw - 1).map(|block| format!("{block} Seed").into());
    }
    let name = match raw {
        0 => "Air",
        2 => "Dirt",
        4 => "Lava",
        6 => "EXIT",
        8 => "Bedrock",
        10 => "Rock",
        18 => "Fist",
        32 => "Wrench",
        _ => find(raw)?.name,
    };
    Some(name.into())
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

/// Everything that is read from the item file. Nothing is ever written to it.
#[derive(Debug, Default)]
pub(super) struct Facts {
    pub tough: BTreeMap<u32, Toughness>,
    pub seeds: BTreeMap<u32, farm::Kind>,
}

/// Blocks with a seed whose number follows theirs, in the order of the item file.
fn sown() -> impl Iterator<Item = (u16, &'static str)> {
    let soil = [(2, "Dirt"), (10, "Rock")];
    soil.into_iter()
        .chain(BLOCKS.iter().map(|b| (b.id, b.name)))
}

/// The items for the seeds of all blocks.
pub(super) fn seeds() -> impl Iterator<Item = ComfortResult<ItemDefinition>> {
    sown().map(|(id, block)| {
        let key = match find(id.into()) {
            Some(block) => block.key.to_owned(),
            None => block.to_lowercase(),
        };
        let name = format!("{block} Seed");
        ItemBuilder::new(u64::from(id) + 1, &format!("{key}_seed"), &name)
            .solid_block(1)
            .with(|i| {
                if let Some(tree) = &mut i.block {
                    tree.solid = false;
                }
            })
            .tag("seed")
            .stack(super::ledger::CAPACITY as u16)
            .build()
    })
}

/// Whether players can hold it.
pub(super) fn exists(raw: u32) -> bool {
    matches!(raw, 2 | 10 | 18 | 32) || find(raw).is_some() || is_seed(raw)
}
fn is_seed(raw: u32) -> bool {
    matches!(raw, 3 | 11) || raw.checked_sub(1).is_some_and(|b| find(b).is_some())
}

/// Reads one record after the other, without going past the end.
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }
    fn short(&mut self) -> Option<i16> {
        self.take(2).map(|b| i16::from_le_bytes([b[0], b[1]]))
    }
    fn long(&mut self) -> Option<i32> {
        let b = self.take(4)?;
        Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// Skips texts with their length in front.
    fn texts(&mut self, n: usize) -> Option<()> {
        for _ in 0..n {
            let length = self.short()? as u16;
            self.take(length.into())?;
        }
        Some(())
    }
}

/// Numbers of one item, from the place after its name.
struct Record {
    damage: u8,
    heals: i32,
    rarity: i16,
    seconds: i32,
    parents: (i16, i16),
}
fn record(r: &mut Reader) -> Option<Record> {
    // Texture, its hash, and nine bytes about its look and kind.
    r.texts(1)?;
    r.take(4 + 9)?;
    r.take(1)?;
    let damage = r.take(1)?[0];
    let heals = r.long()?;
    r.take(1)?;
    let rarity = r.short()?;
    r.take(1)?;
    r.texts(1)?;
    r.take(8)?;
    // Four texts about pets, then the look of the seed.
    r.texts(4)?;
    r.take(16)?;
    let seconds = r.long()?;
    r.take(4)?;
    r.texts(3)?;
    r.take(80)?;
    r.texts(1)?;
    r.take(13 + 4 + 4 + 25)?;
    r.texts(2)?;
    r.take(4 + 4 + 9 + 2)?;
    r.texts(1)?;
    Some(Record {
        damage,
        heals,
        rarity,
        seconds,
        parents: (r.short()?, r.short()?),
    })
}

/// Checks that an item file calls every block and seed by the name it has here, and reads
/// how tough they are and how they grow. With another file the client would show something
/// else than the server means.
pub(super) fn read(file: &[u8]) -> ComfortResult<Facts> {
    const KEY: &[u8; 16] = b"PBG892FXX982ABC*";
    let mut rest = Reader(file);
    let mut facts = Facts::default();
    let both = |(id, name): (u16, &str)| [(id, name.to_owned()), (id + 1, format!("{name} Seed"))];
    for (number, label) in sown().flat_map(both) {
        let bad = |what: &str| {
            ComfortError::config(format!(
                "KELP_QA_BLOCKS: item {number} {what} {label} in KELP_QA_ITEMS"
            ))
        };
        // Number, four bytes of properties, length and the scrambled name.
        let name: Vec<u8> = label
            .bytes()
            .enumerate()
            .map(|(i, c)| c ^ KEY[(i + usize::from(number)) % KEY.len()])
            .collect();
        let (id, length) = (u32::from(number).to_le_bytes(), name.len());
        let found = rest.0.windows(10 + length).position(|w| {
            w[..4] == id && w[8..10] == (length as u16).to_le_bytes() && w[10..] == name
        });
        rest.take(found.ok_or_else(|| bad("is not"))? + 10 + length);
        let item = record(&mut rest).ok_or_else(|| bad("is cut off after"))?;
        let raw = u32::from(number);
        if item.damage < PUNCH || !(1..=60).contains(&item.heals) {
            return Err(bad("has no usable strength as"));
        }
        let toughness = Toughness {
            punches: item.damage / PUNCH,
            heals_after: item.heals as u8,
        };
        facts.tough.insert(raw, toughness);
        if number % 2 == 1 {
            let (seconds, rarity) = (u32::try_from(item.seconds), u8::try_from(item.rarity));
            let (Ok(seconds @ 1..), Ok(rarity)) = (seconds, rarity) else {
                return Err(bad("does not grow as"));
            };
            let parents = match item.parents {
                (a @ 1.., b @ 1..) => Some((a as u32, b as u32)),
                _ => None,
            };
            let kind = farm::Kind {
                seconds,
                rarity,
                parents,
            };
            facts.seeds.insert(raw, kind);
        }
    }
    Ok(facts)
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
        // Every block has a seed of its own, and no seed is a block.
        let seeds: Vec<_> = seeds().map(|s| s.unwrap()).collect();
        assert_eq!(seeds.len(), BLOCKS.len() + 2);
        for seed in seeds {
            let raw = seed.id.get() as u32;
            assert!(exists(raw) && find(raw).is_none());
            assert_eq!(name(raw).unwrap(), seed.name);
        }
        assert!(!exists(5) && !exists(0) && !exists(1));
    }

    #[test]
    fn another_item_file_is_refused() {
        assert!(read(&[7; 4096]).is_err() && read(&[]).is_err());
    }
}
