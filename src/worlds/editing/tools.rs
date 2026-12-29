//! Compound operations. Each is still one transaction, one audit record and one
//! undo step.
use super::*;
use crate::base::{Direction, GameRng, Seed, TileId, WeightedTable};
use std::collections::BTreeMap;

/// What to place at each position of a selection.
pub enum Pattern {
    Solid(Tile),
    /// Alternates like a chessboard.
    Checker(Tile, Tile),
    /// Horizontal or vertical stripes of equal thickness.
    Stripes {
        tiles: Vec<Tile>,
        thickness: u16,
        vertical: bool,
    },
    /// Random mixture. The same seed gives the same result.
    Mix {
        table: WeightedTable<Tile>,
        seed: Seed,
    },
}

impl Pattern {
    pub fn mix(seed: Seed, entries: impl IntoIterator<Item = (u32, Tile)>) -> ComfortResult<Self> {
        Ok(Self::Mix {
            table: WeightedTable::new(entries)?,
            seed,
        })
    }
    /// `None` if the pattern has no tiles.
    pub fn at(&self, p: TilePos) -> Option<Tile> {
        match self {
            Self::Solid(t) => Some(*t),
            Self::Checker(a, b) => Some(if (p.x ^ p.y) & 1 == 0 { *a } else { *b }),
            Self::Stripes {
                tiles,
                thickness,
                vertical,
            } => {
                let along = if *vertical { p.x } else { p.y };
                let band = along.div_euclid(i32::from(*thickness).max(1));
                let count = i32::try_from(tiles.len()).ok().filter(|n| *n > 0)?;
                tiles.get(band.rem_euclid(count) as usize).copied()
            }
            Self::Mix { table, seed } => {
                // Depends on the position only, not on the order of drawing.
                Some(*table.pick(&mut Seed(seed.at(p.x, p.y)).rng()))
            }
        }
    }
}

impl Editor {
    /// Draws a shape filled with a pattern.
    pub fn paint(
        &mut self,
        world: &mut World,
        shape: Shape,
        pattern: &Pattern,
        mask: &Mask,
        now: u64,
    ) -> ComfortResult<WorldChange> {
        let tiles: Vec<_> = shape
            .tiles(world.dimensions().rect())
            .filter_map(|p| Some((p, pattern.at(p)?)))
            .collect();
        self.apply(world, "paint", tiles, mask, now)
    }

    /// Places `tile` on randomly chosen open tiles that lie on solid ground.
    pub fn scatter(
        &mut self,
        world: &mut World,
        rect: TileRect,
        tile: Tile,
        percent: u8,
        rng: &mut GameRng,
        now: u64,
    ) -> ComfortResult<WorldChange> {
        let mut tiles = Vec::new();
        for (p, old) in world.grid().region(rect) {
            let ground = world.tile(p.offset(0, 1)).is_some_and(Tile::is_solid);
            let free = old.is_open() && old.liquid() == crate::worlds::Liquid::None;
            if free && ground && rng.below(100) < u64::from(percent) {
                tiles.push((p, tile.with_bg(old.bg)));
            }
        }
        self.apply(world, "scatter", tiles, &Mask::default(), now)
    }

    /// Rounds rough terrain: solid tiles with few solid neighbours open up and
    /// open tiles with many are filled like the tile next to them. Tiles that
    /// hold details, such as chests, are left alone.
    pub fn smooth(
        &mut self,
        world: &mut World,
        rect: TileRect,
        now: u64,
    ) -> ComfortResult<WorldChange> {
        let grid = world.grid();
        let mut tiles = Vec::new();
        for (p, old) in grid.region(rect) {
            if world.detail(p).is_some() || (!old.is_solid() && !old.is_open()) {
                continue;
            }
            let around = TileRect::new(p.offset(-1, -1), 3, 3);
            let solid = around
                .iter()
                .filter(|q| *q != p && grid.is_solid(*q))
                .count();
            if old.is_solid() && solid <= 3 {
                tiles.push((p, Tile::AIR.with_bg(old.bg)));
            } else if !old.is_solid() && solid >= 5 {
                let like = [
                    Direction::Down,
                    Direction::Left,
                    Direction::Right,
                    Direction::Up,
                ]
                .into_iter()
                .filter_map(|d| grid.get(p.step(d)))
                .find(|t| t.is_solid());
                if let Some(like) = like {
                    // Only the block is copied, not protection or damage.
                    tiles.push((p, Tile::solid(like.fg).with_bg(old.bg)));
                }
            }
        }
        self.apply(world, "smooth", tiles, &Mask::default(), now)
    }

    /// Repeats an area `times` times next to itself.
    pub fn repeat(
        &mut self,
        world: &mut World,
        rect: TileRect,
        direction: Direction,
        times: u16,
        now: u64,
    ) -> ComfortResult<WorldChange> {
        let stamp = Stamp::copy(world.grid(), rect)?;
        let bounds = world.dimensions().rect();
        let (dx, dy) = direction.delta();
        let mut tiles = Vec::new();
        for n in 1..=i32::from(times) {
            let to = rect
                .min
                .offset(dx * rect.width as i32 * n, dy * rect.height as i32 * n);
            if !TileRect::new(to, rect.width, rect.height).intersects(&bounds) {
                break;
            }
            tiles.extend(stamp.place(to));
        }
        self.apply(world, "repeat", tiles, &Mask::default(), now)
    }

    /// Moves an area together with its details, leaving air behind. Refused if
    /// it would leave the world or replace a tile that holds details, because a
    /// chest there would become unreachable.
    pub fn move_area(
        &mut self,
        world: &mut World,
        rect: TileRect,
        to: TilePos,
        now: u64,
    ) -> ComfortResult<WorldChange> {
        let bounds = world.dimensions().rect();
        let target = TileRect::new(to, rect.width, rect.height);
        if rect.is_empty()
            || rect.intersection(&bounds) != rect
            || target.intersection(&bounds) != target
        {
            return Err(ComfortError::validation("area outside the world"));
        }
        let lost = world
            .details()
            .keys()
            .any(|p| target.contains(*p) && !rect.contains(*p));
        if lost {
            return Err(ComfortError::conflict("target holds a chest or label"));
        }
        let (dx, dy) = (to.x - rect.min.x, to.y - rect.min.y);
        let mut tx = world.begin(self.limit);
        for p in rect.iter().filter(|p| !target.contains(*p)) {
            tx.set_detail(world, p, None)?;
            tx.set(world, p, Tile::AIR)?;
        }
        for (p, tile) in world.grid().region(rect) {
            let q = p.offset(dx, dy);
            tx.set(world, q, tile)?;
            tx.set_detail(world, q, world.detail(p).cloned())?;
        }
        let change = world.commit(tx, self.authority)?;
        if !change.tiles.is_empty() {
            self.undo.push(("move", change.tiles.clone()));
            self.redo.clear();
        }
        self.record("move", &change, now);
        Ok(change)
    }
}

/// Number of tiles per foreground block in an area.
pub fn count_blocks(world: &World, rect: TileRect) -> BTreeMap<TileId, usize> {
    let mut counts = BTreeMap::new();
    for (_, tile) in world.grid().region(rect) {
        *counts.entry(tile.fg).or_default() += 1;
    }
    counts
}
