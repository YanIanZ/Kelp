//! Calm ground for worlds that players build in: slopes to walk on, soil with
//! single rocks in it and a few whole caves instead of noise in every column.
use super::noise::{fractal, perlin};
use super::*;
use crate::base::{ComfortResult, GameRng, TileId, TilePos, Vec2};
use crate::worlds::Tile;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LandscapeConfig {
    /// Fewest columns between two steps of the ground. A step is one tile.
    pub tread: u8,
    /// Level columns on either side of the entrance.
    pub clearing: u8,
    /// Caves per 100 columns.
    pub caves: u8,
    /// Untouched ground above rocks and above caves.
    pub cover: (u8, u8),
    /// Tile of the pools above the bedrock, and pools per 100 columns.
    pub pools: Option<(TileId, u8)>,
}

impl LandscapeConfig {
    pub(super) fn is_valid(&self) -> bool {
        (1..=16).contains(&self.tread)
            && self.clearing <= 32
            && self.caves <= 20
            && self.cover.0 >= 2
            && self.cover.1 >= 4
            && self
                .pools
                .is_none_or(|(tile, rate)| !tile.is_air() && rate <= 20)
    }
}

/// Follows broad hills outwards from the entrance, at most one tile at a time.
pub(super) fn heights(ctx: &GenerationContext, l: &LandscapeConfig) -> Vec<i32> {
    let t = &ctx.config.terrain;
    let (width, center) = (ctx.width(), ctx.width() / 2);
    let (ground, relief) = (ctx.row(t.ground), ctx.row(t.relief) as f32);
    let seed = ctx.seed.derive("landscape");
    let wanted = |x: i32| {
        let n = fractal(perlin, seed, x as f32 / f32::from(t.hill_width), 0.37, 2);
        let row = ground as f32 - (n * 2.0).clamp(-1.0, 1.0) * relief;
        row.clamp(6.0, (ctx.floor() - 2) as f32)
    };
    let mut rows = vec![ground; width as usize];
    for side in [-1, 1] {
        let (mut row, mut level) = (ground, 0);
        let mut x = center + side * (i32::from(l.clearing) + 1);
        while (0..width).contains(&x) {
            let off = wanted(x) - row as f32;
            // Ignoring small differences avoids dips of a few columns.
            if off.abs() > 0.8 && level >= i32::from(l.tread) {
                row += if off > 0.0 { 1 } else { -1 };
                level = 0;
            }
            level += 1;
            rows[x as usize] = row;
            x += side;
        }
    }
    rows
}

/// One yes or no per tile, for shapes that are cleaned up before they are placed.
struct Mask {
    width: i32,
    height: i32,
    cells: Vec<bool>,
}

impl Mask {
    fn new(ctx: &GenerationContext) -> Self {
        let (width, height) = (ctx.width(), ctx.height());
        let cells = vec![false; (width * height) as usize];
        Self {
            width,
            height,
            cells,
        }
    }
    fn index(&self, p: TilePos) -> Option<usize> {
        let inside = (0..self.width).contains(&p.x) && (0..self.height).contains(&p.y);
        inside.then_some((p.y * self.width + p.x) as usize)
    }
    fn at(&self, p: TilePos) -> bool {
        self.index(p).is_some_and(|i| self.cells[i])
    }
    fn position(&self, i: usize) -> TilePos {
        TilePos::new(i as i32 % self.width, i as i32 / self.width)
    }
    fn positions(&self) -> impl Iterator<Item = TilePos> + '_ {
        (0..self.cells.len())
            .filter(|&i| self.cells[i])
            .map(|i| self.position(i))
    }
    fn ellipse(&mut self, center: TilePos, rx: i32, ry: i32) {
        for dy in -ry..=ry {
            for dx in -rx..=rx {
                // Half a tile more than the radius avoids single tiles at the poles.
                let (a, b) = (2 * rx + 1, 2 * ry + 1);
                if 4 * (dx * dx * b * b + dy * dy * a * a) <= a * a * b * b {
                    if let Some(i) = self.index(center.offset(dx, dy)) {
                        self.cells[i] = true;
                    }
                }
            }
        }
    }
    /// Every tile takes the side of most of its neighbours.
    fn smooth(&mut self) {
        let next = (0..self.cells.len()).map(|i| {
            let p = self.position(i);
            let around = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)));
            around.filter(|&(dx, dy)| self.at(p.offset(dx, dy))).count() >= 5
        });
        self.cells = next.collect();
    }
    /// Connected areas of `value`.
    fn areas(&self, value: bool) -> Vec<Vec<usize>> {
        let mut seen = vec![false; self.cells.len()];
        let mut areas = Vec::new();
        for start in 0..self.cells.len() {
            if seen[start] || self.cells[start] != value {
                continue;
            }
            seen[start] = true;
            let mut area = vec![start];
            let mut next = 0;
            while next < area.len() {
                let p = self.position(area[next]);
                next += 1;
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let Some(i) = self.index(p.offset(dx, dy)) else {
                        continue;
                    };
                    if !seen[i] && self.cells[i] == value {
                        seen[i] = true;
                        area.push(i);
                    }
                }
            }
            areas.push(area);
        }
        areas
    }
    /// Flips connected areas of `value` with fewer than `least` tiles.
    fn drop_small(&mut self, value: bool, least: usize) {
        for area in self.areas(value) {
            if area.len() < least {
                area.into_iter().for_each(|i| self.cells[i] = !value);
            }
        }
    }
}

/// Replaces everything between the ground line and the bedrock.
pub(super) struct Landscape;
impl GenerationStage for Landscape {
    fn name(&self) -> &'static str {
        "landscape"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let config = ctx.config;
        if config.features.landscape.is_none() {
            return Ok(());
        }
        let palette = &config.palette;
        let block = |tile| Tile::solid(tile).with_bg(palette.cave_wall);
        for x in 0..ctx.width() {
            let (top, below) = ctx.biomes[x as usize].ground(palette);
            let surface = ctx.surface[x as usize];
            for y in surface..ctx.floor() {
                let tile = if y == surface { top } else { below };
                ctx.put(TilePos::new(x, y), block(tile));
            }
        }
        Ok(())
    }
}

/// Caves and pools. Runs after the dungeon and keeps away from it.
pub(super) struct Hollows;
impl GenerationStage for Hollows {
    fn name(&self) -> &'static str {
        "hollows"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let config = ctx.config;
        let Some(l) = &config.features.landscape else {
            return Ok(());
        };
        let palette = &config.palette;
        let wall = palette.cave_wall;
        let caves = caves(ctx, l);
        for p in caves.positions() {
            ctx.put(p, Tile::AIR.with_bg(wall));
        }
        if let Some((tile, rate)) = l.pools {
            pools(ctx, Tile::solid(tile).with_bg(wall), rate);
        }
        stones(ctx, l);
        Ok(())
    }
}

/// Single rocks inside the soil, more of them with depth. Two tiles of soil
/// separate them from each other and from a cave, a room or a pool.
fn stones(ctx: &mut GenerationContext, l: &LandscapeConfig) {
    let mut rng = ctx.rng("landscape-stones");
    let palette = &ctx.config.palette;
    let stone = Tile::solid(palette.rock).with_bg(palette.cave_wall);
    for _ in 0..ctx.width() * ctx.height() / 8 {
        let x = rng.range(0..=ctx.width() - 1);
        let first = ctx.surface[x as usize] + i32::from(l.cover.0);
        let p = TilePos::new(x, rng.range(first.min(ctx.floor() - 1)..=ctx.floor() - 1));
        let depth = (p.y - first).max(0) * 100 / (ctx.floor() - first).max(1);
        let soil = |q: TilePos| {
            let outside = q.x < 0 || q.x >= ctx.width() || q.y >= ctx.floor();
            outside || ctx.get(q).fg == palette.soil
        };
        let clear = (-2..=2).all(|dy| (-2..=2).all(|dx| soil(p.offset(dx, dy))));
        if p.y >= first && clear && (rng.below(100) as i32) < 25 + depth / 2 {
            ctx.put(p, stone);
        }
    }
}

/// Long rooms with a gently winding course, wide enough to walk through.
fn caves(ctx: &GenerationContext, l: &LandscapeConfig) -> Mask {
    let mut rng = ctx.rng("landscape-caves");
    let mut mask = Mask::new(ctx);
    let count = ctx.per_columns(l.caves);
    for n in 0..count {
        // One cave per stretch of the world, so that they do not pile up.
        let stretch = ctx.width() / count;
        let x = n * stretch + rng.range(0..=(stretch - 1).max(0));
        let top = ctx.surface[x as usize] + i32::from(l.cover.1) + 3;
        let bottom = ctx.floor() - 7;
        if top <= bottom {
            let start = TilePos::new(x, rng.range(top..=bottom));
            wander(&mut mask, &mut rng, start);
        }
    }
    for i in 0..mask.cells.len() {
        let p = mask.position(i);
        let first = ctx.surface[p.x as usize] + i32::from(l.cover.1);
        mask.cells[i] &= (first..ctx.floor() - 4).contains(&p.y);
    }
    mask.smooth();
    mask.smooth();
    mask.drop_small(false, 12);
    for area in mask.areas(true) {
        let near = |p: TilePos| {
            let around = (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| p.offset(dx, dy)));
            around.into_iter().any(|q| ctx.is_reserved(q))
        };
        if area.len() < 24 || area.iter().any(|&i| near(mask.position(i))) {
            area.into_iter().for_each(|i| mask.cells[i] = false);
        }
    }
    mask
}

fn wander(mask: &mut Mask, rng: &mut GameRng, start: TilePos) {
    let side = if rng.below(2) == 0 { -1.0 } else { 1.0 };
    let steps = rng.range(10..=22);
    let mut at = start.center();
    let mut slope = 0.0f32;
    for step in 0..steps {
        slope = (slope + (rng.unit() - 0.5) * 0.35).clamp(-0.45, 0.45);
        at = at + Vec2::new(side, slope);
        // Narrow at both ends, highest in the middle.
        let middle = step.min(steps - 1 - step);
        mask.ellipse(
            at.tile(),
            2,
            1 + i32::from(middle > 1) + i32::from(middle > 6),
        );
    }
}

/// Shallow pools in one of the lowest rows.
fn pools(ctx: &mut GenerationContext, liquid: Tile, rate: u8) {
    let mut rng = ctx.rng("landscape-pools");
    let count = ctx.per_columns(rate).max(1);
    let stretch = ctx.width() / count;
    let row = ctx.floor() - 2;
    for n in 0..count {
        for _ in 0..12 {
            let width = rng.range(2..=5);
            let x = n * stretch + 1 + rng.range(0..=(stretch - width - 2).max(0));
            // Never the floor of a cave or a room, where players land.
            let covered = (-1..=width)
                .all(|dx| (-1..2).all(|dy| ctx.get(TilePos::new(x + dx, row + dy)).is_solid()));
            if covered {
                (0..width).for_each(|dx| ctx.put(TilePos::new(x + dx, row), liquid));
                break;
            }
        }
    }
}
