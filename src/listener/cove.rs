//! The cove, the terrain of new worlds where the item file knows its blocks. A level island with
//! the entrance, a beach and shallow water on both sides, and below them a hall, a garden of
//! seaweed and a wreck, joined by ways nobody has to dig. The concept with pictures is
//! `design/prototypes/world-generation.html`.
use super::{blocks, decor, signs};
use crate::base::{ComfortResult, GameRng, TileId, TilePos};
use crate::worlds::generation::{GenerationContext, GenerationStage};
use crate::worlds::{Authority, Tile, World};
use blocks::Kind;

const W: i32 = 128;
const H: i32 = 64;
const DOOR: i32 = W / 2;
/// First row of bedrock.
const FLOOR: i32 = 58;
/// The row of the island, where the ground of all worlds has always been.
const ISLAND: i32 = 32;
const SEA: i32 = ISLAND + 2;
/// Water of the ponds below the ground.
const LEVEL: i32 = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    Air,
    Dirt,
    Rock,
    Lava,
    Bedrock,
    Sand,
    /// A trunk or a mast. Only a wall, so that nobody runs into it.
    Wood,
    Leaf,
    Coral,
    Flower,
    Cave,
    Column,
    Spike,
    Torch,
    Vine,
    Deck,
    Barrel,
    Chest,
    Anchor,
    Clam,
    Web,
    Weed,
}
use Is::*;

/// Walls behind tiles.
const SOIL: u16 = 14;
const PLANKS: u16 = 52;
/// What the item file has to know, and how these blocks have to work.
#[rustfmt::skip]
const PARTS: [(Is, u16, Kind); 17] = [
    (Sand, 442, Kind::Solid), (Wood, PLANKS, Kind::Wall), (Leaf, 1104, Kind::Decor),
    (Coral, 832, Kind::Solid), (Flower, 22, Kind::Decor), (Cave, 3564, Kind::Solid),
    (Column, 3566, Kind::Decor), (Spike, 3570, Kind::Hurts), (Torch, 696, Kind::Switch),
    (Vine, 1308, Kind::Platform), (Deck, 3572, Kind::Platform), (Barrel, 606, Kind::Solid),
    (Chest, 596, Kind::Gate), (Anchor, 1528, Kind::Decor), (Clam, 1530, Kind::Gate),
    (Web, 1238, Kind::Decor), (Weed, 846, Kind::Decor),
];
/// Whether this server can make the cove: every part is a block that players can break.
pub(super) fn is_known() -> bool {
    PARTS
        .iter()
        .all(|(_, id, kind)| blocks::find((*id).into()).is_some_and(|b| b.kind == *kind))
}
pub(super) fn fits(width: u32, height: u32) -> bool {
    (width, height) == (W as u32, H as u32)
}

impl Is {
    /// Holds water and carries players. Coral stands in the water.
    fn holds(self) -> bool {
        matches!(
            self,
            Dirt | Rock | Lava | Bedrock | Sand | Cave | Spike | Barrel | Chest | Clam
        )
    }
    /// Common ground. Everything else is there to look at and leaves nothing when it is broken,
    /// or players would make worlds only to take them apart.
    fn is_ground(self) -> bool {
        matches!(self, Air | Dirt | Rock | Lava | Bedrock | Sand | Cave)
    }
}

struct Map {
    front: Vec<Is>,
    wall: Vec<u16>,
    wet: Vec<bool>,
}
impl Map {
    fn new() -> Self {
        let all = (W * H) as usize;
        Self {
            front: vec![Air; all],
            wall: vec![0; all],
            wet: vec![false; all],
        }
    }
    fn at(x: i32, y: i32) -> Option<usize> {
        ((0..W).contains(&x) && (0..H).contains(&y)).then_some((y * W + x) as usize)
    }
    /// Beyond the world is bedrock.
    fn get(&self, x: i32, y: i32) -> Is {
        Self::at(x, y).map_or(Bedrock, |i| self.front[i])
    }
    fn put(&mut self, x: i32, y: i32, is: Is) {
        if let Some(i) = Self::at(x, y) {
            self.front[i] = is;
        }
    }
    fn is_wet(&self, x: i32, y: i32) -> bool {
        Self::at(x, y).is_some_and(|i| self.wet[i])
    }
    fn flood(&mut self, x: i32, y: i32) {
        if let Some(i) = Self::at(x, y) {
            self.wet[i] = true;
        }
    }
    fn line(&mut self, x: i32, y: i32, wall: u16) {
        if let Some(i) = Self::at(x, y) {
            self.wall[i] = wall;
        }
    }
    /// Makes a tile of the ground hollow.
    fn dig(&mut self, x: i32, y: i32) {
        if self.get(x, y) != Bedrock {
            self.put(x, y, Air);
            self.line(x, y, SOIL);
        }
    }
    /// Puts something into an empty tile.
    fn set(&mut self, x: i32, y: i32, is: Is) -> bool {
        let free = self.get(x, y) == Air;
        if free {
            self.put(x, y, is);
        }
        free
    }
    /// The first and last free row of a column, if there is ground above and below.
    fn shaft(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        if self.get(x, y) != Air {
            return None;
        }
        let (mut up, mut down) = (y, y);
        while self.get(x, up - 1) == Air {
            up -= 1;
        }
        while self.get(x, down + 1) == Air {
            down += 1;
        }
        let held = self.get(x, up - 1).holds() && self.get(x, down + 1).holds();
        held.then_some((up, down))
    }
    /// The lowest row of water of a pond.
    fn bed(&self, x: i32) -> Option<i32> {
        let mut y = LEVEL;
        while self.is_wet(x, y + 1) && !self.get(x, y + 1).holds() {
            y += 1;
        }
        (self.is_wet(x, y) && !self.get(x, y).holds()).then_some(y)
    }
    /// Puts something on the ground of a pond, near a column, instead of coral.
    fn lay(&mut self, x: i32, is: Is) {
        for n in [0, 1, -1, 2, -2, 3, -3, 4, -4] {
            let Some(y) = self.bed(x + n) else { continue };
            if matches!(self.get(x + n, y), Air | Coral) {
                return self.put(x + n, y, is);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Room {
    x: i32,
    y: i32,
    wide: i32,
    high: f32,
}
impl Room {
    fn dig(self, m: &mut Map) -> Self {
        let tall = self.high.ceil() as i32;
        for dy in -tall..=tall {
            for dx in -self.wide..=self.wide {
                let (a, b) = (dx as f32 / self.wide as f32, dy as f32 / self.high);
                if a * a + b * b < 1. {
                    m.dig(self.x + dx, self.y + dy);
                }
            }
        }
        self
    }
    /// A column by its share of the way from the middle to the side.
    fn part(self, percent: i32) -> i32 {
        self.x + (self.wide * percent + 50).div_euclid(100)
    }
    fn columns(self) -> std::ops::RangeInclusive<i32> {
        self.x - self.wide..=self.x + self.wide
    }
    fn ground(self) -> (i32, i32) {
        (self.x, (self.y as f32 + self.high - 1.).round() as i32)
    }
}

fn int(rng: &mut GameRng, least: i32, most: i32) -> i32 {
    rng.range(least..=most)
}
fn often(rng: &mut GameRng, percent: u64) -> bool {
    rng.below(100) < percent
}

/// A way three tiles high that rises by at most one tile a step.
fn way(m: &mut Map, from: (i32, i32), to: (i32, i32)) {
    let (mut x, mut y) = from;
    let mut aside = -1;
    while (x, y) != to {
        if x == to.0 {
            aside = -aside;
            x += aside;
        } else {
            x += (to.0 - x).signum();
        }
        y += (to.1 - y).signum();
        for dy in -2..=0 {
            m.dig(x, y + dy);
            m.dig(x + 1, y + dy);
        }
    }
}

/// Hollows with lava, only where everything around is still soil.
fn lava(m: &mut Map, rng: &mut GameRng) {
    let mut left = int(rng, 7, 9);
    for _ in 0..2000 {
        if left == 0 {
            break;
        }
        let wide = int(rng, 4, 8);
        let (x, y) = (int(rng, 4, W - wide - 4), int(rng, 50, 55));
        let free = (-4..=1).all(|dy| (-3..=wide + 2).all(|dx| m.get(x + dx, y + dy) == Dirt));
        if !free {
            continue;
        }
        left -= 1;
        for dx in -1..=wide {
            m.dig(x + dx, y - 2);
            m.dig(x + dx, y - 1);
        }
        for dx in 0..wide {
            m.put(x + dx, y, Lava);
        }
    }
}

/// Loose lava just above the bedrock, as in other worlds. Comes after the caves have their dark
/// soil, so that only those who dig meet it.
fn embers(m: &mut Map, rng: &mut GameRng) {
    for y in FLOOR - 4..FLOOR {
        for x in 0..W {
            if m.get(x, y) == Dirt && often(rng, 20) {
                m.put(x, y, Lava);
            }
        }
    }
}

/// Single rocks, never two within two tiles.
fn rocks(m: &mut Map, rng: &mut GameRng, top: &[i32]) {
    for y in ISLAND..FLOOR - 1 {
        for x in 0..W {
            if y < top[x as usize] + 4 || m.get(x, y) != Dirt || rng.below(1000) >= 45 {
                continue;
            }
            let near = (-2..=2).any(|dy| (-2..=2).any(|dx| m.get(x + dx, y + dy) == Rock));
            if !near {
                m.put(x, y, Rock);
            }
        }
    }
}

struct Caves {
    hall: Room,
    rests: [Room; 2],
    /// The columns in the middle of the ponds.
    garden: i32,
    wreck: i32,
}

/// Columns of a pond to each side of its middle.
const POND: i32 = 9;

/// A dry hall below the island, and a pond in a cave below each bay. The ways between them end
/// just above the ponds, so no water stands beside air.
fn hollow(m: &mut Map, rng: &mut GameRng) -> Caves {
    let hall = Room {
        x: int(rng, 56, 72),
        y: int(rng, 40, 42),
        wide: int(rng, 10, 13),
        high: 4.,
    }
    .dig(m);
    let middles = [int(rng, 16, 21), W - 1 - int(rng, 16, 21)];
    let rests = middles.map(|x| {
        Room {
            x,
            y: 49,
            wide: int(rng, 8, 10),
            high: 5.,
        }
        .dig(m);
        let rest = Room {
            x: (x + hall.x) / 2 + int(rng, -4, 4),
            y: int(rng, 43, 46),
            wide: int(rng, 4, 6),
            high: 2.4,
        }
        .dig(m);
        way(m, (x, LEVEL - 1), rest.ground());
        way(m, rest.ground(), hall.ground());
        for x in x - 11..=x + 11 {
            for y in LEVEL..FLOOR - 2 {
                match m.get(x, y) {
                    Air => m.flood(x, y),
                    Dirt if m.is_wet(x, y - 1) => {
                        m.put(x, y, Sand);
                        if often(rng, 30) {
                            m.put(x, y - 1, Coral);
                        }
                    }
                    _ => {}
                }
            }
        }
        rest
    });
    // Water runs down and to the sides until soil holds it.
    loop {
        let mut more = false;
        for y in LEVEL..H - 1 {
            for x in 1..W - 1 {
                let beside = m.is_wet(x - 1, y) || m.is_wet(x + 1, y) || m.is_wet(x, y - 1);
                if beside && !m.is_wet(x, y) && m.get(x, y) == Air {
                    m.flood(x, y);
                    more = true;
                }
            }
        }
        if !more {
            break;
        }
    }
    let turned = often(rng, 50);
    Caves {
        hall,
        rests,
        garden: middles[usize::from(turned)],
        wreck: middles[usize::from(!turned)],
    }
}

/// Stalactites, only where players can walk below them.
fn teeth(m: &mut Map, rng: &mut GameRng, columns: impl Iterator<Item = i32>, y: i32, share: u64) {
    for x in columns {
        let Some((up, down)) = m.shaft(x, y) else {
            continue;
        };
        if down - up >= 4 && often(rng, share) && m.get(x - 1, up) != Spike {
            m.put(x, up, Spike);
        }
    }
}

/// What is in the caves. Comes last, and never closes a way.
fn dress(m: &mut Map, rng: &mut GameRng, caves: &Caves) {
    // Dark soil around every hollow.
    let hollow: Vec<bool> = (0..W * H)
        .map(|i| {
            let n = i as usize;
            m.front[n] == Air && m.wall[n] != 0 && i / W > 36
        })
        .collect();
    let hollow = |x, y| Map::at(x, y).is_some_and(|i| hollow[i]);
    for y in 36..FLOOR {
        for x in 1..W - 1 {
            if m.get(x, y) != Dirt {
                continue;
            }
            let within = |n: i32| (-n..=n).any(|dy| (-n..=n).any(|dx| hollow(x + dx, y + dy)));
            if within(1) || within(2) && often(rng, 40) {
                m.put(x, y, Cave);
            }
        }
    }
    hall(m, rng, caves.hall);
    for room in caves.rests {
        m.set(room.x, room.y - 1, Torch);
        for x in room.columns().filter(|x| *x != room.x) {
            let Some((up, down)) = m.shaft(x, room.y) else {
                continue;
            };
            if down - up >= 2 && often(rng, 45) {
                for y in up..up + int(rng, 1, 2) {
                    m.set(x, y, Vine);
                }
            }
        }
    }
    garden(m, rng, caves.garden);
    wreck(m, caves.wreck);
    for x in [caves.garden, caves.wreck] {
        teeth(m, rng, x - POND..=x + POND, 46, 25);
    }
}

/// Columns, torches between them, webs in the corners and barrels.
fn hall(m: &mut Map, rng: &mut GameRng, room: Room) {
    for part in [-55, 0, 55] {
        let x = room.part(part);
        if let Some((up, down)) = m.shaft(x, room.y) {
            (up..=down).for_each(|y| m.put(x, y, Column));
        }
    }
    for part in [-28, 28] {
        m.set(room.part(part), room.y, Torch);
    }
    for part in [-80, 80] {
        let x = room.part(part);
        if let Some((up, _)) = m.shaft(x, room.y) {
            m.put(x, up, Web);
        }
    }
    let x = room.part(if often(rng, 50) { -40 } else { 40 });
    if let Some((_, down)) = m.shaft(x, room.y) {
        m.put(x, down, Barrel);
        if often(rng, 50) && m.get(x + 1, down + 1).holds() {
            m.set(x + 1, down, Barrel);
        }
    }
    teeth(m, rng, room.columns(), room.y, 40);
}

/// Seaweed around a clam.
fn garden(m: &mut Map, rng: &mut GameRng, middle: i32) {
    m.lay(middle, Clam);
    for x in middle - POND..=middle + POND {
        let Some(y) = m.bed(x).filter(|_| m.get(x, LEVEL) == Air) else {
            continue;
        };
        if often(rng, 60) {
            let high = int(rng, 1, (y - LEVEL).max(1));
            for y in (y - high).max(LEVEL)..=y {
                m.set(x, y, Weed);
            }
        }
    }
}

/// What is left of a ship, with a deck above the water.
fn wreck(m: &mut Map, middle: i32) {
    let side = if middle < DOOR { -1 } else { 1 };
    let mut x = middle + side * 2;
    while m.get(x, LEVEL - 1) == Air {
        m.put(x, LEVEL - 1, Deck);
        x += side;
    }
    while x != middle {
        x -= side;
        if m.get(x, LEVEL - 1) == Deck && m.set(x, LEVEL - 2, Chest) {
            break;
        }
    }
    // The hull gets narrower to the ground, and the mast is broken.
    for row in 0..6 {
        for n in 1 + row..12 {
            let (x, y) = (middle + side * n, LEVEL - 1 + row);
            // A hollow with lava can be right beside the pond.
            if !m.get(x, y).holds() && (y < LEVEL || m.is_wet(x, y)) {
                m.line(x, y, PLANKS);
            }
        }
    }
    for y in LEVEL - 4..LEVEL - 1 {
        m.set(middle + side * 4, y, Wood);
    }
    m.lay(middle - side * 2, Anchor);
    for n in [1, 3, 4] {
        let x = middle + side * n;
        if let Some(y) = m.bed(x).filter(|y| *y > LEVEL + 1) {
            m.set(x, y, Barrel);
        }
    }
}

fn tree(m: &mut Map, rng: &mut GameRng, x: i32) {
    let high = int(rng, 3, 5);
    for n in 1..=high {
        m.put(x, ISLAND - n, Wood);
    }
    for dy in -1i32..=1 {
        for dx in -2i32..=2 {
            if dx.abs() + dy.abs() < 3 {
                m.set(x + dx, ISLAND - high - 1 + dy, Leaf);
            }
        }
    }
}

fn draw(rng: &mut GameRng) -> (Map, Vec<i32>) {
    let mut m = Map::new();
    // A level island in the middle, a beach on both sides, then the bay.
    let (left, right) = (int(rng, 30, 36), W - 1 - int(rng, 30, 36));
    let mut top = vec![ISLAND; W as usize];
    for (from, side) in [(left, -1), (right, 1)] {
        let (mut x, mut y, mut same) = (from, ISLAND, 0);
        while (0..W).contains(&x) {
            if same == 0 {
                same = int(rng, 1, 3);
                let edge = if side < 0 { x } else { W - 1 - x };
                if edge < 8 {
                    y -= 1;
                } else if y < 38 + int(rng, 0, 2) {
                    y += 1;
                }
            }
            same -= 1;
            top[x as usize] = y;
            x += side;
        }
    }
    let beach = |x: i32| x < left - 1 || x > right + 1;
    for x in 0..W {
        let ground = top[x as usize];
        for y in ground..H {
            let is = match y {
                FLOOR.. => Bedrock,
                _ if beach(x) && y < ground + 3 => Sand,
                _ => Dirt,
            };
            m.put(x, y, is);
            m.line(x, y, SOIL);
        }
        (SEA..ground).for_each(|y| m.flood(x, y));
    }
    let caves = hollow(&mut m, rng);
    lava(&mut m, rng);
    rocks(&mut m, rng, &top);
    dress(&mut m, rng, &caves);
    embers(&mut m, rng);
    for x in 1..W - 1 {
        let y = top[x as usize];
        if m.get(x, y) != Sand || y <= SEA {
            continue;
        }
        if y - SEA >= 3 && often(rng, 34) {
            let high = int(rng, 2, y - SEA);
            (y - high..y).for_each(|y| m.put(x, y, Weed));
        } else if often(rng, 12) {
            m.put(x, y - 1, Coral);
        }
    }
    for x in [left + int(rng, 3, 5), right - int(rng, 3, 5)] {
        tree(&mut m, rng, x);
    }
    for x in left..=right {
        if (x - DOOR).abs() > 4 && m.get(x, ISLAND - 1) == Air && often(rng, 8) {
            m.put(x, ISLAND - 1, Flower);
        }
    }
    (m, top)
}

/// Replaces the level ground of other worlds. Entrance and exit come after it.
pub(super) struct Cove;
impl GenerationStage for Cove {
    fn name(&self) -> &'static str {
        "live-cove"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let (m, top) = draw(&mut ctx.rng("live-cove"));
        for y in 0..H {
            for x in 0..W {
                let i = (y * W + x) as usize;
                let (is, wall) = (m.front[i], m.wall[i]);
                let mut tile = match is {
                    Air | Wood => Tile::AIR,
                    Dirt => Tile::solid(ctx.config.palette.soil),
                    Rock => Tile::solid(ctx.config.palette.rock),
                    Bedrock => Tile::solid(ctx.config.palette.bedrock),
                    Lava => Tile::solid(TileId(4)),
                    _ => {
                        let part = PARTS
                            .iter()
                            .find(|p| p.0 == is)
                            .expect("every part is there");
                        Tile::decor(TileId(part.1)).with_flag(part.2.flags(false))
                    }
                };
                tile.bg = TileId(if is == Wood { PLANKS } else { wall });
                if !is.is_ground() || is == Air && wall == PLANKS {
                    tile = tile.with_flag(decor::NATURAL);
                }
                // Things on the ground of the water are in it as well.
                let soaks = !is.holds() || matches!(is, Barrel | Chest | Clam);
                if soaks && m.wet[i] {
                    tile = tile.with_flag(decor::wet());
                }
                ctx.put(TilePos::new(x, y), tile);
            }
        }
        ctx.surface = top;
        Ok(())
    }
}

/// Gives switches and gates their state, without which nobody could turn or open them. A chest
/// has no room for goods, so there is never anything in one.
pub(super) fn finish(world: &mut World) -> ComfortResult<()> {
    let found: Vec<_> = world
        .grid()
        .iter()
        .filter(|(_, t)| t.has(decor::NATURAL))
        .filter_map(|(p, t)| {
            let part = PARTS.iter().find(|part| part.1 == t.fg.0)?;
            let words = match part.0 {
                // Clients draw a torch without fire until it is switched on.
                Torch => signs::Words::Switch(true),
                _ => signs::Words::of(part.2, part.1.into())?,
            };
            Some((p, words))
        })
        .collect();
    let mut tx = world.begin(found.len());
    for (p, words) in found {
        tx.set_detail(world, p, Some(words.detail()))?;
    }
    let edit = world.stage(&tx, Authority::Server)?;
    world.apply_edit(&edit)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::generated::{make, Shape};
    use super::*;
    use crate::base::{Seed, WorldId};
    use crate::worlds::TileFlags;
    use std::collections::BTreeSet;

    fn world(name: &str) -> World {
        make(&WorldId::parse(name).unwrap(), 128, 64, Shape::Cove).unwrap()
    }
    fn tile(world: &World, x: i32, y: i32) -> Tile {
        world.tile(TilePos::new(x, y)).unwrap()
    }
    fn id(is: Is) -> u16 {
        PARTS.iter().find(|p| p.0 == is).unwrap().1
    }

    #[test]
    fn the_surface_has_a_level_island_and_steps_of_one() {
        for n in 0..500 {
            let (m, top) = draw(&mut Seed(n).rng());
            assert!(top.windows(2).all(|w| (w[0] - w[1]).abs() <= 1), "{n}");
            assert!(
                (DOOR - 26..=DOOR + 26).all(|x| top[x as usize] == ISLAND),
                "{n}"
            );
            for (x, ground) in (0..W).zip(&top) {
                // Nothing solid is above the ground, and the cliffs at the edges stay low.
                let high = (0..*ground).any(|y| m.get(x, y).holds());
                assert!(!high, "{n}: {x}");
                assert!((ISLAND - 4..=40).contains(ground), "{n}: {x} {ground}");
                for y in 0..H {
                    assert_eq!(m.get(x, y) == Bedrock, y >= FLOOR, "{n}: {x},{y}");
                }
            }
        }
    }

    #[test]
    fn water_is_held_and_lava_and_spikes_are_out_of_the_way() {
        for n in 0..500 {
            let (m, top) = draw(&mut Seed(n).rng());
            for y in 0..H {
                for x in 0..W {
                    if m.is_wet(x, y) {
                        for (x, y) in [(x - 1, y), (x + 1, y), (x, y + 1)] {
                            let held = m.is_wet(x, y) || m.get(x, y).holds();
                            assert!(held, "{n}: water beside {x},{y}");
                        }
                    }
                    let hull = m.wall[(y * W + x) as usize] == PLANKS;
                    assert!(!hull || y < LEVEL || m.is_wet(x, y), "{n}: hull at {x},{y}");
                    match m.get(x, y) {
                        Lava => assert!(y >= top[x as usize] + 8, "{n}: {x},{y}"),
                        Spike => assert!((1..=3).all(|d| !m.get(x, y + d).holds()), "{n}: {x},{y}"),
                        Rock => {
                            let rocks = (-1..=1).flat_map(|a| (-1..=1).map(move |b| (a, b)));
                            let near = rocks.filter(|(a, b)| m.get(x + a, y + b) == Rock);
                            assert_eq!(near.count(), 1, "{n}: {x},{y}");
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    #[test]
    fn there_is_a_lot_of_lava_but_none_beside_the_ways() {
        let (mut least, mut all) = (usize::MAX, 0);
        for n in 0..500 {
            let (m, _) = draw(&mut Seed(n).rng());
            let lava = m.front.iter().filter(|f| **f == Lava).count();
            (least, all) = (least.min(lava), all + lava);
            // Everything that can be reached without digging.
            let start = (16..=21).find(|x| !m.get(*x, LEVEL - 1).holds()).unwrap();
            let (mut seen, mut next) = (BTreeSet::new(), vec![(start, LEVEL - 1)]);
            while let Some((x, y)) = next.pop() {
                assert_ne!(m.get(x, y), Lava, "{n}: {x},{y}");
                if !m.get(x, y).holds() && seen.insert((x, y)) {
                    next.extend([(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]);
                }
            }
        }
        println!("lava: at least {least}, {} in the middle", all / 500);
        assert!(least >= 70, "{least}");
    }

    #[test]
    fn all_caves_are_joined_and_have_one_of_each_treasure() {
        for n in 0..500 {
            let rng = &mut Seed(n).rng();
            let (m, _) = draw(rng);
            for is in [Chest, Clam, Anchor] {
                assert_eq!(
                    m.front.iter().filter(|f| **f == is).count(),
                    1,
                    "{n}: {is:?}"
                );
            }
            // From above the water of one pond to the other, without digging.
            let start = (16..=21).find(|x| !m.get(*x, LEVEL - 1).holds()).unwrap();
            let (mut seen, mut next) = (BTreeSet::new(), vec![(start, LEVEL - 1)]);
            while let Some((x, y)) = next.pop() {
                let solid = m.get(x, y).holds() || m.get(x, y) == Coral;
                if !solid && seen.insert((x, y)) {
                    next.extend([(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]);
                }
            }
            for (from, to) in [(106, 111), (56, 72)] {
                assert!(seen.iter().any(|(x, _)| (from..=to).contains(x)), "{n}");
            }
            assert!(
                seen.iter().all(|(_, y)| *y >= ISLAND),
                "{n}: open to the sky"
            );
        }
    }

    #[test]
    fn worlds_are_stable_and_their_entrance_is_where_it_always_was() {
        for n in 0..50 {
            let name = format!("BAY{n}");
            let made = world(&name);
            assert_eq!(made.grid(), world(&name).grid());
            assert_eq!(made.spawn(), TilePos::new(DOOR, ISLAND - 1));
            assert_eq!(tile(&made, DOOR, ISLAND - 1).fg.0, 6);
            let below = tile(&made, DOOR, ISLAND);
            assert!(below.fg.0 == 8 && below.has(TileFlags::PROTECTED));
            for x in [DOOR - 2, DOOR + 2] {
                assert_eq!(
                    tile(&made, x, ISLAND),
                    Tile::solid(TileId(2)).with_bg(TileId(SOIL))
                );
            }
        }
        assert_ne!(world("BAY1").grid(), world("BAY2").grid());
    }

    #[test]
    fn treasures_are_marked_and_the_chest_is_shut_and_empty() {
        let made = world("WRECK");
        let ground = [0, 2, 4, 6, 8, 10, id(Sand), id(Cave)];
        for (p, t) in made.grid().iter() {
            let plain = ground.contains(&t.fg.0) && t.bg.0 != PLANKS;
            let marked = t.has(decor::NATURAL);
            // A barrel in front of the hull is marked, and so is the bare hull.
            assert_eq!(marked, !plain, "{p:?}: {t:?}");
        }
        let chest = made.grid().iter().find(|(_, t)| t.fg.0 == id(Chest));
        let (p, chest) = chest.unwrap();
        assert!(chest.is_solid());
        let words = signs::Words::read(made.detail(p).unwrap()).unwrap();
        assert!(words == signs::Words::Switch(false));
        for (p, _) in made.grid().iter().filter(|(_, t)| t.fg.0 == id(Torch)) {
            assert!(signs::Words::read(made.detail(p).unwrap()).unwrap().is_on());
        }
        // Switches and gates, and nothing else, say something.
        let states = made
            .grid()
            .iter()
            .filter(|(_, t)| [id(Torch), id(Chest), id(Clam)].contains(&t.fg.0));
        assert_eq!(made.details().len(), states.count());
    }

    #[test]
    fn the_mark_stays_hidden_and_goes_with_the_block() {
        let made = decor::NATURAL;
        assert_eq!(decor::drawn(made), 0);
        assert_eq!(
            decor::water(TileFlags(made.0 | decor::wet().0)),
            decor::wet()
        );
        assert_eq!(decor::keeps(made, TileFlags::NONE), made);
    }

    /// Writes worlds for a picture: `KELP_COVE=DIR cargo test cove::tests::picture -- --ignored`.
    #[test]
    #[ignore]
    fn picture() {
        let dir = std::env::var("KELP_COVE").unwrap();
        for name in ["HARBOR", "REEF12", "PEARL7"] {
            let mut out = String::new();
            for (_, t) in world(name).grid().iter() {
                out += &format!("{} {} {}\n", t.fg.0, t.bg.0, decor::drawn(t.flags));
            }
            std::fs::write(format!("{dir}/{name}.txt"), out).unwrap();
        }
    }
}
