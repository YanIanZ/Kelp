//! Items beyond dirt and rock. The table below is what Kelp always knows. With an item file
//! every plain block that has a seed joins it, and all clothes that can be traded.
//! Numbers, names and kinds were read from the item
//! file of client 5.63 (version 27). [`read`] compares the names again at start.
use super::cases::Form;
use super::colors;
use super::decor;
use super::effects;
use super::farm;
use super::farmables;
use super::fishing;
use super::forging;
use super::kitchen::{self, CROPS, OVENS};
use super::lockers::BOXES;
use super::locks::LOCKS;
use super::mixing;
use super::pets;
use super::providers::{self, PROVIDERS};
use super::sewing;
use super::sky;
use super::steam;
use super::synth;
use super::wares;
use super::wealth;
use super::worms;
use crate::items::{ItemBuilder, ItemCategory, ItemDefinition};
use comfort::prelude::*;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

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
    /// Stands in front like [`Decor`] and says something.
    Sign,
    /// Stands in front like [`Decor`] and leads somewhere.
    Door,
    /// Doors can lead to it.
    Marker,
    /// Stands in front like [`Decor`]. Players post something on it.
    Board,
    /// The same, but only the owner reads it.
    Mailbox,
    /// A mailbox that stops players.
    SolidMailbox,
    /// Stops players. A punch throws it.
    Dice,
    /// Holds goods. Players stand on a shelf, walk past a mannequin, and the others stop them.
    Case(Form),
    /// Sells goods for gems. Players walk past it.
    Vending,
    /// Stores goods for the owner. Stops players.
    Locker,
    /// Stands in front like [`Decor`] and gives something again and again.
    Provides,
    /// Stands in front like [`Decor`]. Players cook in it.
    Oven,
    /// Stops players and sends those who stand on it back.
    Hurts,
    /// Players who touch it come back to it.
    Checkpoint,
    /// Stands in front like [`Decor`]. A punch turns it on and off.
    Switch,
    /// The same, but it stops players.
    SolidSwitch,
    /// Stops players until a punch opens it.
    Gate,
    /// Stands in front like [`Decor`]. A punch gives the world this weather, or takes it away.
    Weather(u8),
    /// The same with settings.
    Sky(sky::Form),
    /// Stops players, and decides who may build around it.
    Lock,
    /// Cloth goes in, and clothes come out.
    Sewing,
    /// Stops players until a punch opens it. The next one mixes what was dropped into it.
    Mixer,
    /// Stops players. Has tanks to its right.
    Synth,
    /// Stops players. Clients draw the chemical in it.
    Tank,
    /// Stands in front like [`Decor`]. Fuel heats it.
    Forge,
    /// The same, to the left of a forge. Players work on it.
    Anvil,
    /// Stands in front as well. It lives, and gives thread.
    Worm,
    /// Stands in front. A battle pet lives in it.
    Cage,
    /// Stands in front, and is only there until somebody beats it.
    Trainer,
    /// Leads steam on, or does something with it.
    Steam(steam::Role),
}
use Kind::*;

impl Kind {
    /// How players move at it. Only a [`Gate`] cares whether it is on, which means open.
    pub fn flags(self, on: bool) -> TileFlags {
        match self {
            Solid | Hurts | SolidSwitch | SolidMailbox | Dice | Locker | Lock | Synth | Tank => {
                TileFlags::SOLID
            }
            Gate | Mixer if !on => TileFlags::SOLID,
            Steam(steam::Role::Door) if !on => TileFlags::SOLID,
            Steam(steam::Role::Spikes) if on => crate::worlds::flags::HAZARD,
            Steam(role) if role.is_solid() => TileFlags::SOLID,
            Platform | Case(Form::Shelf) => TileFlags::PLATFORM,
            Case(Form::Mannequin) => TileFlags::NONE,
            Case(_) => TileFlags::SOLID,
            _ => TileFlags::NONE,
        }
    }
    pub fn switches(self) -> bool {
        matches!(
            self,
            Switch | SolidSwitch | Gate | Mixer | Weather(_) | Sky(_)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Block {
    pub id: u16,
    pub key: &'static str,
    /// Exactly as in the item file.
    pub name: &'static str,
    pub kind: Kind,
    /// Gems for a pack of [`PACK`], or more if the item file calls it rare.
    pub price: u16,
}
pub(super) const PACK: u8 = 10;
/// Machines and their price. The item file calls them too rare for the store, and they always
/// come back when they are broken.
const MACHINES: [(u16, u16); 2] = [(2978, 150), (9268, 250)];
/// Gems for any weather machine. They have no seed, and nearly all share one rarity.
const WEATHER_PRICE: u16 = 100;

const fn b(id: u16, key: &'static str, name: &'static str, kind: Kind, price: u16) -> Block {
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

/// Something to wear.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Cloth {
    pub id: u16,
    pub name: &'static str,
    /// Place on the body, as the item file counts them.
    pub slot: u8,
    pub price: u16,
}
pub(super) const SLOTS: [&str; 9] = [
    "Hair", "Shirt", "Pants", "Feet", "Face", "Hand", "Back", "Mask", "Neck",
];

/// Something that players only hold, such as an egg.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Good {
    pub id: u16,
    pub name: &'static str,
    /// It has a seed, whose tree bears it.
    pub grows: bool,
}

/// Sorted by number.
#[derive(Debug, Default)]
pub(super) struct Table {
    blocks: Vec<Block>,
    clothes: Vec<Cloth>,
    goods: Vec<Good>,
    /// Blocks with a left and a right side.
    flips: Vec<u16>,
    notes: BTreeMap<u16, Note>,
}
/// What the item file tells players about an item.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Note {
    /// In the words of the original, with its codes for colors. Empty if there is nothing.
    pub about: String,
    pub rarity: i16,
    /// The wrench opens something in the original.
    pub wrench: bool,
}
/// Set once at start, before anything asks for an item, and never changed.
static TABLE: OnceLock<Table> = OnceLock::new();

pub(super) fn install(table: Table) {
    let _ = TABLE.set(table);
}
pub(super) fn all() -> &'static [Block] {
    TABLE.get().map_or(&BLOCKS, |t| &t.blocks)
}
pub(super) fn clothes() -> &'static [Cloth] {
    TABLE.get().map_or(&[], |t| &t.clothes)
}
pub(super) fn goods() -> &'static [Good] {
    TABLE.get().map_or(&[], |t| &t.goods)
}
/// Whether a block has a left and a right side.
pub(super) fn flips(raw: u32) -> bool {
    let all = TABLE.get().map_or(&[][..], |t| &t.flips);
    u16::try_from(raw).is_ok_and(|raw| all.binary_search(&raw).is_ok())
}
/// Of everything that players can hold, but not of seeds.
pub(super) fn note(raw: u32) -> Option<&'static Note> {
    TABLE.get()?.notes.get(&u16::try_from(raw).ok()?)
}
fn good(raw: u32) -> Option<&'static Good> {
    goods().iter().find(|g| u32::from(g.id) == raw)
}
pub(super) fn find(raw: u32) -> Option<&'static Block> {
    let all = all();
    let at = all.binary_search_by_key(&raw, |b| b.id.into()).ok()?;
    Some(&all[at])
}
/// Whether it sends players back who stand on it.
pub(super) fn hurts(raw: u32) -> bool {
    raw == 4 || find(raw).is_some_and(|b| b.kind == Hurts)
}
pub(super) fn cloth(raw: u32) -> Option<&'static Cloth> {
    let all = clothes();
    let at = all.binary_search_by_key(&raw, |c| c.id.into()).ok()?;
    Some(&all[at])
}
impl Cloth {
    pub fn definition(&self) -> ComfortResult<ItemDefinition> {
        ItemBuilder::new(self.id.into(), &format!("cloth{}", self.id), self.name)
            .tag("clothing")
            .stack(super::ledger::CAPACITY as u16)
            .build()
    }
}

impl Good {
    pub fn definition(&self) -> ComfortResult<ItemDefinition> {
        ItemBuilder::new(self.id.into(), &format!("good{}", self.id), self.name)
            .stack(super::ledger::CAPACITY as u16)
            .build()
    }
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
        112 => "Gems",
        _ => match cloth(raw) {
            Some(cloth) => cloth.name,
            None => match good(raw) {
                Some(good) => good.name,
                None => find(raw)?.name,
            },
        },
    };
    Some(name.into())
}

impl Block {
    /// How many the store sells at once.
    pub fn pack(&self) -> u8 {
        match self.kind {
            Vending | Locker | Provides | Oven | Weather(_) | Sky(_) | Lock | Sewing | Mixer
            | Synth | Forge | Anvil | Worm | Cage | Trainer => 1,
            _ => PACK,
        }
    }
    pub fn definition(&self) -> ComfortResult<ItemDefinition> {
        let new = ItemBuilder::new(self.id.into(), self.key, self.name);
        let new = match self.kind {
            Wall => new.category(ItemCategory::Background),
            kind => new.solid_block(1).with(|i| {
                if let Some(block) = &mut i.block {
                    let flags = kind.flags(false);
                    block.solid = flags.contains(TileFlags::SOLID);
                    block.platform = flags.contains(TileFlags::PLATFORM);
                }
            }),
        };
        new.stack(super::ledger::CAPACITY as u16).build()
    }

    /// The tile with this block in it, or None if its layer is taken.
    pub fn placed(&self, tile: TileCell) -> Option<TileCell> {
        if self.kind == Wall {
            return (tile.bg_raw == 0).then_some(TileCell {
                bg_raw: self.id,
                ..tile
            });
        }
        (tile.fg_raw == 0).then_some(TileCell {
            fg_raw: self.id.into(),
            flags: self.kind.flags(false),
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
    /// Seconds in which clients draw each provider getting ready.
    pub providers: BTreeMap<u32, u32>,
    pub table: Table,
}

/// Blocks with a seed whose number follows theirs, in the order of the item file.
fn sown(blocks: &'static [Block]) -> impl Iterator<Item = (u16, &'static str)> {
    let soil = [(2, "Dirt"), (10, "Rock")];
    soil.into_iter()
        .chain(blocks.iter().map(|b| (b.id, b.name)))
}

/// The items for the seeds of all blocks and crops.
pub(super) fn seeds() -> impl Iterator<Item = ComfortResult<ItemDefinition>> {
    let crops = goods().iter().filter(|g| g.grows).map(|g| (g.id, g.name));
    sown(all()).chain(crops).map(|(id, block)| {
        let key = match find(id.into()) {
            Some(block) => block.key.to_owned(),
            None if good(id.into()).is_some() => format!("good{id}"),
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

/// An item by its number, or by its displayed name (with spaces or `_`).
pub(super) fn named(text: &str) -> Option<u32> {
    let text = text.trim();
    if let Ok(raw) = text.parse() {
        return Some(raw).filter(|raw| exists(*raw));
    }
    fn norm(s: &str) -> impl Iterator<Item = u8> + '_ {
        s.bytes().map(|b| match b {
            b' ' => b'_',
            b => b.to_ascii_lowercase(),
        })
    }
    let same = |name: &str| norm(name).eq(norm(text));
    let blocks = all().iter().map(|b| (u32::from(b.id), b.name));
    let clothes = clothes().iter().map(|c| (u32::from(c.id), c.name));
    let mut all = [(2, "Dirt"), (10, "Rock")]
        .into_iter()
        .chain(blocks)
        .chain(clothes)
        .chain(goods().iter().map(|g| (u32::from(g.id), g.name)));
    if let Some((raw, _)) = all.find(|(_, name)| same(name)) {
        return Some(raw);
    }
    let lower = text.to_ascii_lowercase();
    let stem = lower
        .strip_suffix("_seed")
        .or_else(|| lower.strip_suffix(" seed"))
        .filter(|t| t.parse::<u32>().is_err())?;
    let block = named(stem)?;
    Some(block + 1).filter(|raw| is_seed(*raw))
}

/// The number of the weather that a machine makes.
pub(super) fn weather(raw: u32) -> Option<u8> {
    match find(raw)?.kind {
        Weather(number) => Some(number),
        _ => None,
    }
}
/// Whether players can hold it.
pub(super) fn exists(raw: u32) -> bool {
    matches!(raw, 2 | 10 | 18 | 32)
        || find(raw).is_some()
        || is_seed(raw)
        || cloth(raw).is_some()
        || good(raw).is_some()
}
fn is_seed(raw: u32) -> bool {
    let sown = |b| find(b).is_some() || good(b).is_some_and(|g| g.grows);
    matches!(raw, 3 | 11) || raw.checked_sub(1).is_some_and(sown)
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
    fn text(&mut self) -> Option<String> {
        let length = self.short()? as u16;
        let text = self.take(length.into())?;
        Some(String::from_utf8_lossy(text).into_owned())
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

/// What is used of one item.
struct Record {
    name: String,
    /// More properties, such as whether its seed can be found.
    editable: u8,
    /// Properties, such as whether players may trade it.
    property: u8,
    action: u8,
    collision: u8,
    damage: u8,
    heals: i32,
    slot: u8,
    rarity: i16,
    seconds: i32,
    parents: (i16, i16),
    /// What a weather machine does.
    weather: i32,
    about: String,
}
/// One record of version 27.
fn record(r: &mut Reader) -> Option<(u32, Record)> {
    const KEY: &[u8; 16] = b"PBG892FXX982ABC*";
    let id = u32::try_from(r.long()?).ok()?;
    let bits = r.take(4)?;
    let length = r.short()? as u16;
    let name = r.take(length.into())?.iter().enumerate();
    let name: Vec<u8> = name
        .map(|(i, c)| c ^ KEY[(i + id as usize) % KEY.len()])
        .collect();
    // Texture, its hash, and nine bytes about its look and kind.
    r.texts(1)?;
    r.take(4 + 9)?;
    let hit = r.take(2)?;
    let heals = r.long()?;
    let slot = r.take(1)?[0];
    let rarity = r.short()?;
    r.take(1)?;
    r.texts(1)?;
    r.take(4)?;
    let weather = r.long()?;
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
    let about = r.text()?;
    let parents = (r.short()?, r.short()?);
    r.take(1)?;
    r.texts(1)?;
    r.take(5)?;
    r.texts(1)?;
    let record = Record {
        name: String::from_utf8_lossy(&name).into_owned(),
        editable: bits[0],
        property: bits[1],
        action: bits[2],
        collision: hit[0],
        damage: hit[1],
        heals,
        slot,
        rarity,
        seconds,
        parents,
        weather,
        about,
    };
    Some((id, record))
}
fn records(file: &[u8]) -> Option<BTreeMap<u32, Record>> {
    let mut r = Reader(file);
    let (version, count) = (r.short()?, r.long()?);
    if version != 27 {
        return None;
    }
    let all: Option<BTreeMap<_, _>> = (0..count).map(|_| record(&mut r)).collect();
    all.filter(|_| r.0.is_empty())
}

impl Record {
    const BLOCK: u8 = 17;
    const WALL: u8 = 18;
    const PLATFORM: u8 = 14;
    const SEED: u8 = 19;
    const CLOTHES: u8 = 20;
    const SIGN: u8 = 10;
    const DOOR: u8 = 2;
    const PORTAL: u8 = 26;
    /// Signs that name a destination for doors instead of showing a text.
    const MARKERS: [u32; 4] = [1684, 1912, 4446, 4482];
    /// For staff, tests or one player only.
    const HIDDEN: u8 = 0x80 | 0x04 | 0x01;
    /// The picture of a letter, which is no board although the item file says so.
    const LETTER: u32 = 660;
    /// Called deadly or painful in the item file, but only for decoration.
    const HARMLESS: [u32; 6] = [454, 1128, 1520, 1706, 2748, 14906];

    /// Not for staff, tests or one player only, not without a rarity, and not made up by
    /// another server, which shows in codes for colors.
    fn is_ordinary(&self) -> bool {
        self.property & Self::HIDDEN == 0 && (1..999).contains(&self.rarity) && self.is_named()
    }
    fn is_named(&self) -> bool {
        (1..=64).contains(&self.name.len())
            && self
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" -_'.,:&!()/#+".contains(&b))
            && !self.name.to_ascii_lowercase().contains("null")
    }
    fn toughness(&self) -> Option<Toughness> {
        let usable = self.damage >= PUNCH && (1..=60).contains(&self.heals);
        usable.then_some(Toughness {
            punches: self.damage / PUNCH,
            heals_after: self.heals as u8,
        })
    }
    fn growth(&self) -> Option<farm::Kind> {
        let (Ok(seconds @ 1..), 1..) = (u32::try_from(self.seconds), self.rarity) else {
            return None;
        };
        Some(farm::Kind {
            seconds,
            rarity: self.rarity(),
            parents: match self.parents {
                (a @ 1.., b @ 1..) => Some((a as u32, b as u32)),
                _ => None,
            },
            returns: false,
            seedless: false,
            farmable: false,
        })
    }
    fn rarity(&self) -> u8 {
        u8::try_from(self.rarity.max(0)).unwrap_or(u8::MAX)
    }
    fn kind(&self, raw: u32) -> Option<Kind> {
        let acts = (self.action, self.collision);
        if let Some(role) = steam::role(raw, &self.name, acts) {
            return Some(Steam(role));
        }
        match acts {
            (Self::WALL, _) => Some(Wall),
            (Self::PLATFORM, _) | (Self::BLOCK, 2) => Some(Platform),
            (Self::BLOCK, 1) => Some(Solid),
            (Self::BLOCK, 0) => Some(Decor),
            (Self::SIGN, 0) if Self::MARKERS.contains(&raw) => Some(Marker),
            (Self::SIGN, 0) => Some(Sign),
            (Self::DOOR | Self::PORTAL, 0) => Some(Door),
            (33, 0) => Some(Mailbox),
            (33, 1) => Some(SolidMailbox),
            (34, 0) if raw != Self::LETTER => Some(Board),
            (36, 1) => Some(Dice),
            (38, 0) if providers::find(raw).is_some() => Some(Provides),
            (98, 0) if OVENS.iter().any(|o| u32::from(o.0) == raw) => Some(Oven),
            (73, 0) if raw == u32::from(sewing::MACHINE) => Some(Sewing),
            (39, 4) => Some(Mixer),
            (96, 1) if raw == u32::from(synth::TANK) => Some(Tank),
            (66, 0) if raw == u32::from(forging::FORGE) => Some(Forge),
            (47, 1) => Some(Case(Form::Gifts)),
            (49, 0) => Some(Case(Form::Mannequin)),
            (61, 1) => Some(Case(Form::Display)),
            (83, 2) => Some(Case(Form::Shelf)),
            // Spikes and everything like lava.
            (6 | 16 | 25, 1) if Self::HARMLESS.contains(&raw) => Some(Solid),
            (6 | 16 | 25, 1) => Some(Hurts),
            // Clients bounce and slide by themselves, and play sounds and pictures.
            (7 | 11 | 21 | 24 | 29, 1) => Some(Solid),
            (7, 2) => Some(Platform),
            (11 | 21, 0) => Some(Decor),
            (22, _) => Some(Wall),
            (27, 0) => Some(Checkpoint),
            // These belong to adventures and to steam.
            (31, _)
                if ["Adventure ", "Steam "]
                    .iter()
                    .any(|s| self.name.starts_with(s)) =>
            {
                None
            }
            (12 | 31 | 122, 0) => Some(Switch),
            (12, 1) => Some(SolidSwitch),
            (31 | 32, 4) => Some(Gate),
            // Anything else works in its own way.
            _ => None,
        }
    }
    /// Weather machines. Most need nothing but a punch, the others have settings.
    fn weather(&self, raw: u32) -> Option<Kind> {
        if self.collision != 0 || self.property & Self::HIDDEN != 0 || !self.is_named() {
            return None;
        }
        if let Some(form) = sky::form(raw) {
            let known = form.number().is_none_or(|n| i32::from(n) == self.weather);
            return (known && self.action == form.action()).then_some(Sky(form));
        }
        let plain = self.action == 41 || sky::carries_bytes(raw) && self.action == 81;
        let number = u8::try_from(self.weather).ok().filter(|n| *n != 0);
        number.filter(|_| plain).map(Weather)
    }
    /// Clothes. Rare ones cost more, and nothing more than most players can ever pay.
    fn price(&self, least: i16) -> u16 {
        (least + self.rarity / 8).clamp(least, 60) as u16
    }
}

/// Reads an item file of client 5.63. It has to call every block of [`BLOCKS`] and its seed
/// by the name it has here, or the client would show something else than the server means.
pub(super) fn read(file: &[u8]) -> ComfortResult<Facts> {
    let all = records(file).ok_or_else(|| {
        ComfortError::config("KELP_QA_BLOCKS: KELP_QA_ITEMS is no item file of version 27")
    })?;
    let mut facts = Facts::default();
    let mut add = |id: u16, name: &str| -> Option<()> {
        let (block, seed) = (all.get(&id.into())?, all.get(&(u32::from(id) + 1))?);
        if block.name != name || seed.name != format!("{name} Seed") || seed.action != Record::SEED
        {
            return None;
        }
        const RETURNS: u8 = 0x02;
        const SEEDLESS: u8 = 0x10;
        let growth = farm::Kind {
            returns: block.property & RETURNS != 0,
            seedless: block.editable & SEEDLESS != 0,
            farmable: farmables::contains(name),
            ..seed.growth()?
        };
        let (tough, seedling) = (block.toughness()?, seed.toughness()?);
        facts.tough.insert(id.into(), tough);
        facts.tough.insert(u32::from(id) + 1, seedling);
        facts.seeds.insert(u32::from(id) + 1, growth);
        Some(())
    };
    for (id, name) in sown(&BLOCKS) {
        add(id, name).ok_or_else(|| {
            ComfortError::config(format!(
                "KELP_QA_BLOCKS: item {id} is not a usable {name} in KELP_QA_ITEMS"
            ))
        })?;
    }
    let mut blocks = BTreeMap::new();
    // More than the gems that ten of them leave.
    let cost = |id: u16, least: u16| {
        let rarity = all.get(&(u32::from(id) + 1)).map_or(0, Record::rarity);
        least + farm::worth_of_ten(rarity)
    };
    for mut known in BLOCKS {
        known.price = cost(known.id, known.price);
        blocks.insert(known.id, known);
    }
    let (mut clothes, mut grown) = (Vec::new(), Vec::new());
    // Names live as long as the process, like those of the table above.
    let forever = |name: &str| -> &'static str { Box::leak(name.to_owned().into_boxed_str()) };
    for (raw, item) in &all {
        let Ok(id) = u16::try_from(*raw) else {
            continue;
        };
        if !item.is_ordinary() || id % 2 == 1 || matches!(id, 2 | 10) || blocks.contains_key(&id) {
            continue;
        }
        if item.action == Record::CLOTHES && usize::from(item.slot) < SLOTS.len() {
            clothes.push(Cloth {
                id,
                name: forever(&item.name),
                slot: item.slot,
                price: item.price(8),
            });
        } else if CROPS.contains(&id) {
            if add(id, &item.name).is_some() {
                grown.push(id);
            }
        } else if let Some(kind) = item.kind(*raw) {
            if add(id, &item.name).is_some() {
                let least = if kind == Solid { 5 } else { 3 };
                let block = b(
                    id,
                    forever(&format!("block{id}")),
                    forever(&item.name),
                    kind,
                    cost(id, least),
                );
                blocks.insert(id, block);
            }
        }
    }
    let machines = MACHINES.map(|(id, price)| (id, price, Vending, (62, 0)));
    let boxes = BOXES.map(|(id, price, _, action)| (id, price, Locker, (action, 1)));
    let locks = LOCKS.map(|(id, price, _)| (id, price, Lock, (3, 1)));
    let processor = [
        (synth::PROCESSOR, synth::PRICE, Synth, (95, 1)),
        (
            forging::ANVIL,
            forging::ANVIL_PRICE,
            Anvil,
            (Record::BLOCK, 0),
        ),
        (worms::WORM, worms::PRICE, Worm, (72, 0)),
        (pets::CAGE, pets::CAGE_PRICE, Cage, (77, 0)),
        (pets::TRAINER, 0, Trainer, (78, 0)),
    ];
    let machines = machines.into_iter().chain(processor);
    for (id, price, kind, acts) in machines.chain(boxes).chain(locks) {
        let item = all
            .get(&id.into())
            .filter(|i| (i.action, i.collision) == acts);
        if let Some((item, tough)) = item.and_then(|i| Some((i, i.toughness()?))) {
            // Without a kind in the farm nothing of it is a matter of chance.
            facts.tough.insert(id.into(), tough);
            let (key, name) = (forever(&format!("block{id}")), forever(&item.name));
            blocks.insert(id, b(id, key, name, kind, price));
        }
    }
    for (raw, item) in &all {
        let (Ok(id), Some(kind), Some(tough)) =
            (u16::try_from(*raw), item.weather(*raw), item.toughness())
        else {
            continue;
        };
        facts.tough.insert(*raw, tough);
        let (key, name) = (forever(&format!("block{id}")), forever(&item.name));
        let price = match kind {
            Sky(_) => WEATHER_PRICE * 6 / 5,
            _ => WEATHER_PRICE,
        };
        blocks.insert(id, b(id, key, name, kind, price));
    }
    let mut given = BTreeMap::new();
    for p in &PROVIDERS {
        let raw = u32::from(p.id);
        let item = all.get(&raw).filter(|i| (i.action, i.collision) == (38, 0));
        // It needs everything that it gives, by a name that clients know.
        let goods = p.goods.iter().map(|(id, _)| {
            let good = all.get(&u32::from(*id)).filter(|g| !g.name.is_empty())?;
            Some((*id, good.name.as_str()))
        });
        let goods: Option<BTreeMap<_, _>> = goods.collect();
        let (Some(item), Some(goods)) = (item, goods) else {
            continue;
        };
        let (Some(tough), Ok(seconds @ 1..)) = (item.toughness(), u32::try_from(item.seconds))
        else {
            continue;
        };
        // The ordinary ones have seeds and are here already, but at the price of a pack.
        facts.tough.entry(raw).or_insert(tough);
        let block = blocks.entry(p.id).or_insert_with(|| {
            let key = forever(&format!("block{}", p.id));
            b(p.id, key, forever(&item.name), Provides, p.price)
        });
        block.price = p.price;
        facts.providers.insert(raw, seconds);
        given.extend(goods);
    }
    for (id, price) in OVENS {
        let item = all.get(&id.into());
        let item = item.filter(|i| (i.action, i.collision) == (98, 0));
        let Some((item, tough)) = item.and_then(|i| Some((i, i.toughness()?))) else {
            continue;
        };
        facts.tough.entry(id.into()).or_insert(tough);
        let block = blocks.entry(id).or_insert_with(|| {
            let key = forever(&format!("block{id}"));
            b(id, key, forever(&item.name), Oven, price)
        });
        block.price = price;
    }
    for (id, price) in [
        (sewing::MACHINE, sewing::PRICE),
        (forging::FORGE, forging::FORGE_PRICE),
    ] {
        if let Some(machine) = blocks.get_mut(&id) {
            machine.price = price;
        }
    }
    let made = sewing::made().chain(mixing::made()).chain(forging::made());
    for id in made
        .chain(fishing::made())
        .chain(worms::pets())
        .chain(pets::made())
        .chain([decor::BRUSH, colors::MIRROR])
    {
        let item = all.get(&id.into());
        let item = item.filter(|i| i.is_named() && i.property & Record::HIDDEN == 0);
        let Some(item) = item.filter(|_| !blocks.contains_key(&id)) else {
            continue;
        };
        let name = forever(&item.name);
        if item.action == Record::CLOTHES && usize::from(item.slot) < SLOTS.len() {
            clothes.push(Cloth {
                id,
                name,
                slot: item.slot,
                price: 0,
            });
        } else if let (Some(kind), Some(tough)) = (item.kind(id.into()), item.toughness()) {
            // Without a kind in the farm it always comes back.
            facts.tough.insert(id.into(), tough);
            blocks.insert(id, b(id, forever(&format!("block{id}")), name, kind, 0));
        }
    }
    // Hardly any of them has a rarity, so nobody could make a pet without this.
    for (id, price) in pets::breeds() {
        let item = all.get(&id.into());
        let item = item.filter(|i| i.is_named() && i.property & Record::HIDDEN == 0);
        let item = item.filter(|i| i.action == Record::CLOTHES && !i.is_ordinary());
        let Some(item) = item.filter(|i| usize::from(i.slot) < SLOTS.len()) else {
            continue;
        };
        // What comes from somewhere else already is not sold.
        if !clothes.iter().any(|c| c.id == id) {
            clothes.push(Cloth {
                id,
                name: forever(&item.name),
                slot: item.slot,
                price,
            });
        }
    }
    // The item file calls these too rare to be found, because only the store has them. Without a
    // price no other page sells them.
    for id in wares::ids() {
        let item = all.get(&id.into());
        let item = item.filter(|i| i.is_named() && i.property & Record::HIDDEN == 0);
        let known = blocks.contains_key(&id) || clothes.iter().any(|c| c.id == id);
        let known = known || wealth::is_lock(id.into());
        let Some(item) = item.filter(|i| !known && !i.is_ordinary()) else {
            continue;
        };
        let name = forever(&item.name);
        if item.action == Record::CLOTHES && usize::from(item.slot) < SLOTS.len() {
            clothes.push(Cloth {
                id,
                name,
                slot: item.slot,
                price: 0,
            });
        } else if let (Some(kind), Some(tough)) = (item.kind(id.into()), item.toughness()) {
            facts.tough.insert(id.into(), tough);
            blocks.insert(id, b(id, forever(&format!("block{id}")), name, kind, 0));
        }
    }
    if let Some(mirror) = blocks.get_mut(&colors::MIRROR) {
        mirror.price = colors::MIRROR_PRICE;
    }
    clothes.sort_unstable_by_key(|c| c.id);
    clothes.dedup_by_key(|c| c.id);
    // Nobody would mix what the store has for a few gems.
    for cloth in &mut clothes {
        let made = mixing::made().chain(pets::made());
        if made.into_iter().any(|id| id == cloth.id) {
            cloth.price = 0;
        }
        if cloth.id == forging::APRON {
            cloth.price = forging::APRON_PRICE;
        }
        if let Some(gear) = fishing::GEAR.iter().find(|g| g.0 == cloth.id) {
            cloth.price = gear.1;
        }
        if cloth.id == pets::LEASH {
            cloth.price = pets::LEASH_PRICE;
        }
        if cloth.id == decor::BRUSH {
            cloth.price = decor::BRUSH_PRICE;
        }
    }
    // Results that nobody wears or places are only held.
    let held = mixing::made().chain(forging::made()).filter(|id| {
        let item = all.get(&u32::from(*id));
        item.is_some_and(|i| i.action != Record::CLOTHES && i.is_named())
    });
    let shelves = kitchen::goods()
        .chain(sewing::goods())
        .chain(synth::goods());
    let shelves = shelves
        .chain(forging::goods())
        .chain(worms::goods())
        .chain(effects::goods())
        .chain(decor::goods())
        .chain(colors::goods())
        .chain(fishing::goods())
        .chain(pets::goods())
        .chain(wealth::goods())
        .chain(held);
    for id in shelves.chain(grown.iter().copied()) {
        let item = all.get(&id.into()).filter(|i| !i.name.is_empty());
        // The Gingerbread Man is a dish that players wear.
        let known = blocks.contains_key(&id) || clothes.iter().any(|c| c.id == id);
        if let Some(item) = item.filter(|_| !known) {
            given.insert(id, item.name.as_str());
        }
    }
    // Without all of its goods a provider is nothing.
    blocks.retain(|id, b| b.kind != Provides || facts.providers.contains_key(&(*id).into()));
    const SIDES: u8 = 0x01;
    const WRENCH: u8 = 0x02;
    let two_sided = |id: &&u16| {
        let item = all.get(&u32::from(**id));
        item.is_some_and(|i| i.editable & SIDES != 0)
    };
    let mut held = BTreeSet::from([2, 10, 18, 32]);
    held.extend(blocks.keys().copied());
    held.extend(clothes.iter().map(|c| c.id));
    held.extend(given.keys().copied());
    let notes = held.into_iter().filter_map(|id| {
        let item = all.get(&id.into())?;
        let about = match item.about.trim() {
            "No info." => String::new(),
            about => about.to_owned(),
        };
        let note = Note {
            about,
            rarity: item.rarity,
            wrench: item.editable & WRENCH != 0,
        };
        Some((id, note))
    });
    let notes = notes.collect();
    let goods = given.into_iter().map(|(id, name)| Good {
        id,
        name: forever(name),
        grows: grown.contains(&id),
    });
    facts.table = Table {
        notes,
        flips: blocks.keys().filter(two_sided).copied().collect(),
        goods: goods.collect(),
        blocks: blocks.into_values().collect(),
        clothes,
    };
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
    fn blocks_that_act_are_told_apart_by_action_and_collision() {
        let kind = |raw, name: &str, action, collision| {
            let item = Record {
                name: name.into(),
                editable: 0,
                property: 0,
                action,
                collision,
                damage: 18,
                heals: 8,
                slot: 0,
                rarity: 1,
                seconds: 1,
                parents: (0, 0),
                weather: 0,
                about: String::new(),
            };
            item.kind(raw)
        };
        assert_eq!(kind(162, "Death Spikes", 6, 1), Some(Hurts));
        assert_eq!(kind(330, "Cactus", 25, 1), Some(Hurts));
        assert_eq!(kind(1706, "Lazy Cobra", 6, 1), Some(Solid));
        assert_eq!(kind(194, "Mushroom", 7, 1), Some(Solid));
        assert_eq!(kind(410, "Checkpoint", 27, 0), Some(Checkpoint));
        assert_eq!(kind(696, "Torch", 12, 0), Some(Switch));
        assert_eq!(kind(64, "Olde Timey Radio", 12, 1), Some(SolidSwitch));
        assert_eq!(kind(598, "Dragon Gate", 31, 4), Some(Gate));
        let door = Some(Steam(steam::Role::Door));
        assert_eq!(kind(3286, "Steam Door", 31, 4), door);
        // An item file that calls it something else gets no steam, and no gate either.
        assert_eq!(kind(3286, "Steam Gate", 31, 4), None);
        assert_eq!(kind(3558, "Steam Engine", 79, 0), None);
        assert_eq!(kind(3282, "Steam Organ", 71, 1), None);
        assert_eq!(kind(4706, "Adventure Barrier", 31, 8), None);
        assert_eq!(kind(656, "Mailbox", 33, 0), Some(Mailbox));
        assert_eq!(kind(1006, "Blue Mailbox", 33, 1), Some(SolidMailbox));
        assert_eq!(kind(658, "Bulletin Board", 34, 0), Some(Board));
        assert_eq!(kind(660, "Letter", 34, 0), None);
        assert_eq!(kind(456, "Dice Block", 36, 1), Some(Dice));
        assert_eq!(kind(1452, "Donation Box", 47, 1), Some(Case(Form::Gifts)));
        assert_eq!(
            kind(2946, "Display Block", 61, 1),
            Some(Case(Form::Display))
        );
        assert_eq!(kind(3794, "Display Shelf", 83, 2), Some(Case(Form::Shelf)));
        assert_eq!(kind(1420, "Mannequin", 49, 0), Some(Case(Form::Mannequin)));
        let solid = |kind: Kind, on| kind.flags(on).contains(TileFlags::SOLID);
        assert!(solid(Gate, false) && !solid(Gate, true));
        assert!(solid(SolidSwitch, true) && !solid(Switch, false) && solid(Hurts, false));
        assert!(hurts(4) && !hurts(2));
    }

    #[test]
    fn a_weather_machine_needs_a_number_and_no_settings() {
        let made = |raw, action, weather, property| {
            let item = Record {
                name: "Weather Machine - Mt. Growmore".into(),
                editable: 0,
                property,
                action,
                collision: 0,
                damage: 60,
                heals: 2,
                slot: 0,
                rarity: 999,
                seconds: 0,
                parents: (0, 0),
                weather,
                about: String::new(),
            };
            item.weather(raw)
        };
        assert_eq!(made(932, 41, 64, 2), Some(Weather(64)));
        assert_eq!(made(4892, 81, 33, 2), Some(Weather(33)));
        assert_eq!(made(3694, 81, 28, 2), Some(Sky(sky::Form::Heat)));
        assert_eq!(made(5958, 89, 400, 2), Some(Sky(sky::Form::Epoch)));
        // Not what this server means by them.
        assert_eq!(made(3694, 81, 27, 2), None);
        assert_eq!(made(16094, 89, 85, 2), None);
        for (action, weather, property) in [(41, 0, 2), (41, 400, 2), (41, 88, 0x82), (81, 4, 2)] {
            assert_eq!(made(932, action, weather, property), None);
        }
        assert!(Weather(4).switches() && !Weather(4).flags(true).contains(TileFlags::SOLID));
    }

    /// Actions for which clients read more bytes than a plain tile has, whatever its flags say.
    /// Without them they take the next tiles for those bytes, and crash. From client 5.62, as
    /// Wureta found it.
    #[rustfmt::skip]
    const MORE_BYTES: [u8; 83] = [
        2, 3, 10, 13, 19, 26, 33, 34, 36, 38, 40, 43, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57,
        59, 61, 62, 63, 65, 66, 67, 68, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86,
        87, 88, 89, 91, 92, 93, 96, 97, 98, 99, 100, 101, 102, 103, 104, 105, 106, 109, 111, 113, 115,
        116, 117, 118, 123, 124, 125, 126, 127, 130, 131, 133, 134, 137, 140,
    ];

    #[test]
    fn clients_get_the_bytes_that_they_always_read() {
        use super::super::signs::{attachment, Words};
        let mut seen = 0;
        let mut check = |action: u8, kind: Kind, raw: u32| {
            // Those are drawn by the farm, which tests it.
            if kind == Provides {
                return;
            }
            if MORE_BYTES.contains(&action) || matches!(action, 141 | 142) {
                let nobody = AccountId::new(1).unwrap();
                let words = match kind {
                    Lock => Some(Words::Lock(super::super::locks::blank(raw, nobody, "A"))),
                    _ => Words::of(kind, raw),
                };
                let words = words.unwrap_or_else(|| panic!("{action} {kind:?}"));
                let (flag, bytes) = attachment(raw, &words);
                assert!(
                    flag & 0x0001_0000 != 0 && !bytes.is_empty(),
                    "{action} {kind:?}"
                );
                seen += 1;
            }
        };
        for action in 0..=u8::MAX {
            for collision in 0..=8 {
                let item = Record {
                    name: "Block".into(),
                    editable: 0,
                    property: 0,
                    action,
                    collision,
                    damage: 18,
                    heals: 8,
                    slot: 0,
                    rarity: 1,
                    seconds: 1,
                    parents: (0, 0),
                    weather: 0,
                    about: String::new(),
                };
                // A marker, and anything else.
                for raw in [1684, 5000] {
                    if let Some(kind) = item.kind(raw) {
                        check(action, kind, raw);
                    }
                }
            }
        }
        for (id, _, _, action) in BOXES {
            check(action, Locker, id.into());
        }
        check(73, Sewing, sewing::MACHINE.into());
        check(96, Tank, synth::TANK.into());
        check(66, Forge, forging::FORGE.into());
        check(72, Worm, worms::WORM.into());
        for (id, ..) in LOCKS {
            check(3, Lock, id.into());
        }
        for (id, _) in MACHINES {
            check(62, Vending, id.into());
        }
        for (id, _) in OVENS {
            check(98, Oven, id.into());
        }
        check(41, Weather(4), 932);
        check(81, Weather(33), 4892);
        for raw in [3694, 3832, 5000, 5958, 10058] {
            let form = sky::form(raw).unwrap();
            check(form.action(), Sky(form), raw);
        }
        assert!(seen > 20, "{seen}");
    }

    #[test]
    fn another_item_file_is_refused() {
        assert!(read(&[7; 4096]).is_err() && read(&[]).is_err());
    }

    #[test]
    fn named_accepts_spaces_underscores_and_seeds() {
        assert_eq!(named("14"), Some(14));
        assert_eq!(named("cave background"), Some(14));
        assert_eq!(named("Cave_Background"), Some(14));
        assert_eq!(named("Cave Background Seed"), Some(15));
        assert_eq!(named("cave_background_seed"), Some(15));
        assert_eq!(named("wood block"), Some(100));
        assert_eq!(named("dirt seed"), Some(3));
    }
}
