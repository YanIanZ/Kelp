//! Optional features. All are off by default, have their own random streams and
//! run only when configured, so they never change worlds made without them.
use super::*;
use crate::base::{ComfortError, ComfortResult, GameRng, TileId, TilePos, TileRect};
use crate::worlds::{Liquid, Tile, TileFlags};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Layer of another kind of rock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrataRule {
    pub tile: TileId,
    /// Upper and lower edge as percentages of the world height.
    pub rows: (u8, u8),
    /// Largest shift of the edges, in tiles.
    pub wobble: u8,
}

/// Connected underground rooms. Every room can be reached from every other one
/// on foot, without digging.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DungeonConfig {
    pub rooms: u8,
    pub wall: TileId,
    pub background: TileId,
    /// Decoration placed on the floor in the middle of each room.
    #[serde(default)]
    pub centerpiece: Option<TileId>,
    /// Smallest distance between a room and the surface.
    pub min_depth: u8,
    /// Players cannot break the walls.
    #[serde(default)]
    pub protected: bool,
}

/// Platforms of natural ground high above the surface.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkyIslandConfig {
    /// Islands per 100 columns, at least one.
    pub rate: u8,
    pub width: (u8, u8),
    /// Free rows between an island and the ground below it.
    pub clearance: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaveSurface {
    Floor,
    Ceiling,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaveDecorRule {
    pub tile: TileId,
    pub on: CaveSurface,
    /// Percentage of suitable positions.
    pub percent: u8,
    /// Tiles below the surface.
    pub depth: (u16, u16),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FeatureConfig {
    pub landscape: Option<LandscapeConfig>,
    pub strata: Vec<StrataRule>,
    pub dungeon: Option<DungeonConfig>,
    pub sky_islands: Option<SkyIslandConfig>,
    pub cave_decor: Vec<CaveDecorRule>,
}

impl FeatureConfig {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
    pub(super) fn validate(&self) -> ComfortResult<()> {
        let checks = [
            (
                "landscape",
                self.landscape
                    .as_ref()
                    .is_none_or(LandscapeConfig::is_valid),
            ),
            (
                "strata",
                self.strata.len() <= 16
                    && self.strata.iter().all(|s| {
                        !s.tile.is_air() && s.rows.0 < s.rows.1 && s.rows.1 <= 100 && s.wobble <= 16
                    }),
            ),
            (
                "dungeon",
                self.dungeon.as_ref().is_none_or(|d| {
                    (1..=32).contains(&d.rooms)
                        && !d.wall.is_air()
                        && !d.background.is_air()
                        && d.min_depth >= 4
                }),
            ),
            (
                "sky_islands",
                self.sky_islands.as_ref().is_none_or(|s| {
                    s.rate <= 10 && s.width.0 >= 5 && s.width.0 <= s.width.1 && s.clearance >= 6
                }),
            ),
            (
                "cave_decor",
                self.cave_decor.len() <= 32
                    && self
                        .cave_decor
                        .iter()
                        .all(|c| !c.tile.is_air() && c.percent <= 100 && c.depth.0 <= c.depth.1),
            ),
        ];
        match checks.iter().find(|(_, ok)| !ok) {
            Some((name, _)) => Err(ComfortError::config(format!(
                "generation setting 'features.{name}' is invalid"
            ))),
            None => Ok(()),
        }
    }
}

/// Replaces plain rock only, so ores, caves and soil keep their shape.
pub(super) struct Strata;
impl GenerationStage for Strata {
    fn name(&self) -> &'static str {
        "strata"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let (config, rock) = (ctx.config, ctx.config.palette.rock);
        for (i, rule) in config.features.strata.iter().enumerate() {
            let seed = ctx.seed.derive(&format!("strata{i}"));
            for x in 0..ctx.width() {
                let wave = noise::perlin(seed, x as f32 / 18.0, 0.5);
                let shift = (wave * f32::from(rule.wobble)).round() as i32;
                for y in ctx.row(rule.rows.0) + shift..ctx.row(rule.rows.1) + shift {
                    let p = TilePos::new(x, y);
                    let old = ctx.get(p);
                    if old.fg == rock && !ctx.is_reserved(p) {
                        ctx.put(
                            p,
                            Tile {
                                fg: rule.tile,
                                ..old
                            },
                        );
                    }
                }
            }
        }
        Ok(())
    }
}

/// Free height of rooms' doors and corridors.
const HALL: i32 = 3;
/// Columns of a shaft. Two ledges of half this width alternate.
const SHAFT: i32 = 4;
/// Players jump three tiles.
const LEDGE_EVERY: i32 = 3;
/// Columns between two rooms: shaft, its walls and a step on either side.
const GAP: i32 = SHAFT + 4;

struct Room {
    left: i32,
    width: i32,
    /// Row of the ground.
    floor: i32,
    height: i32,
}

/// Rooms from left to right, joined by halls and climbable shafts.
pub(super) struct Dungeon;
impl GenerationStage for Dungeon {
    fn name(&self) -> &'static str {
        "dungeon"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let Some(d) = &ctx.config.features.dungeon else {
            return Ok(());
        };
        let style = ctx.config.terrain.style;
        if matches!(style, TerrainStyle::Empty | TerrainStyle::Floating) {
            ctx.notes.push("dungeon: no ground to build in".into());
            return Ok(());
        }
        let mut rng = ctx.rng("dungeon");
        let rooms = plan(ctx, d, &mut rng);
        if rooms.len() < usize::from(d.rooms) {
            ctx.notes
                .push(format!("dungeon: room for {} of {}", rooms.len(), d.rooms));
        }
        let mut open = BTreeSet::new();
        let mut ledges = BTreeSet::new();
        let mut dig = |x: i32, y: i32, w: i32, h: i32| {
            open.extend(TileRect::new(TilePos::new(x, y), w as u32, h as u32).iter());
        };
        for r in &rooms {
            dig(r.left, r.floor - r.height, r.width, r.height);
        }
        for pair in rooms.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let start = a.left + a.width;
            let shaft = start + 2;
            dig(start, a.floor - HALL, 2, HALL);
            dig(shaft + SHAFT, b.floor - HALL, b.left - shaft - SHAFT, HALL);
            let (top, bottom) = (a.floor.min(b.floor), a.floor.max(b.floor));
            dig(shaft, top - HALL, SHAFT, bottom - top + HALL);
            // The highest ledge must touch the upper hall, so count from there.
            let rows: Vec<i32> = (1..)
                .map(|k| bottom - k * LEDGE_EVERY)
                .take_while(|row| *row > top)
                .collect();
            for (from_top, row) in rows.into_iter().rev().enumerate() {
                let left = (a.floor < b.floor) == (from_top % 2 == 0);
                let x = shaft + if left { 0 } else { SHAFT / 2 };
                ledges.extend((0..SHAFT / 2).map(|dx| TilePos::new(x + dx, row)));
            }
        }
        let flag = |t: Tile| {
            if d.protected {
                t.with_flag(TileFlags::PROTECTED)
            } else {
                t
            }
        };
        let wall = flag(Tile::solid(d.wall).with_bg(d.background));
        for p in &open {
            let around = TileRect::new(p.offset(-1, -1), 3, 3);
            for q in around.iter().filter(|q| !open.contains(q)) {
                ctx.put(q, wall);
            }
            let inside = Tile::AIR.with_bg(d.background);
            ctx.put(*p, if ledges.contains(p) { wall } else { inside });
        }
        for r in &rooms {
            let middle = TilePos::new(r.left + r.width / 2, r.floor - 1);
            if let Some(tile) = d.centerpiece {
                ctx.put(middle, Tile::decor(tile).with_bg(d.background));
            }
            ctx.notes
                .push(format!("dungeon room {},{}", middle.x, middle.y));
        }
        if let (Some(first), Some(last)) = (rooms.first(), rooms.last()) {
            let top = rooms.iter().map(|r| r.floor - r.height).min().unwrap_or(0);
            let low = rooms.iter().map(|r| r.floor).max().unwrap_or(0);
            ctx.reserved.push(TileRect::from_corners(
                TilePos::new(first.left - 1, top - 1),
                TilePos::new(last.left + last.width, low),
            ));
        }
        Ok(())
    }
}

/// As many rooms as fit in a row somewhere in the world.
fn plan(ctx: &GenerationContext, d: &DungeonConfig, rng: &mut GameRng) -> Vec<Room> {
    let sizes: Vec<(i32, i32)> = (0..d.rooms)
        .map(|_| (rng.range(7..=13), rng.range(4..=6)))
        .collect();
    let mut count = sizes.len();
    let span =
        |n: usize| sizes[..n].iter().map(|(w, _)| w).sum::<i32>() + GAP * (n as i32 - 1).max(0) + 2;
    while count > 0 && span(count) > ctx.width() - 2 {
        count -= 1;
    }
    let left = rng.range(1..=(ctx.width() - 1 - span(count)).max(1)) + 1;
    let columns = left as usize..(left + span(count)).min(ctx.width()) as usize;
    let lowest_ground = ctx.surface[columns].iter().max().copied().unwrap_or(0);
    let highest = lowest_ground + i32::from(d.min_depth);
    let mut at = left;
    let mut rooms = Vec::new();
    for (width, height) in sizes.into_iter().take(count) {
        let (top, bottom) = (highest + height, ctx.floor() - 2);
        if top > bottom {
            break;
        }
        rooms.push(Room {
            left: at,
            width,
            floor: rng.range(top..=bottom),
            height,
        });
        at += width + GAP;
    }
    rooms
}

pub(super) struct SkyIslands;
impl GenerationStage for SkyIslands {
    fn name(&self) -> &'static str {
        "sky_islands"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let Some(s) = &ctx.config.features.sky_islands else {
            return Ok(());
        };
        let mut rng = ctx.rng("sky-islands");
        let wanted = ctx.per_columns(s.rate).max(1);
        let mut placed = 0;
        for _ in 0..wanted * 8 {
            if placed == wanted {
                break;
            }
            let width = rng.range(i32::from(s.width.0)..=i32::from(s.width.1));
            let depth = (width / 4).clamp(2, 6);
            if width + 2 >= ctx.width() {
                continue;
            }
            let x = rng.range(1..=ctx.width() - width - 1);
            let columns = x as usize..(x + width) as usize;
            let ground = ctx.surface[columns].iter().min().copied().unwrap_or(0);
            // Four rows above the island leave room to stand and jump.
            let lowest = ground - i32::from(s.clearance) - depth - 1;
            if lowest < 4 {
                continue;
            }
            let y = rng.range(4..=lowest);
            let area = TileRect::new(TilePos::new(x, y), width as u32, depth as u32 + 1);
            let clear = area.inflate(3);
            if ctx.reserved.iter().any(|r| r.intersects(&clear))
                || ctx.grid.region(clear).any(|(_, t)| t.is_solid())
            {
                continue;
            }
            for dx in 0..width {
                let (top, below) = ctx.biomes[(x + dx) as usize].ground(&ctx.config.palette);
                // A flat top over half an ellipse.
                let side = 2 * dx + 1 - width;
                let thick = (0..=depth)
                    .take_while(|t| {
                        side * side * depth * depth + t * t * width * width
                            <= width * width * depth * depth
                    })
                    .count() as i32;
                for dy in 0..thick {
                    let tile = if dy == 0 { top } else { below };
                    ctx.put(TilePos::new(x + dx, y + dy), Tile::solid(tile));
                }
            }
            ctx.reserved.push(area);
            placed += 1;
        }
        ctx.notes.push(format!("sky islands: {placed}"));
        Ok(())
    }
}

/// Decorates natural cave surfaces, leaving liquids and built areas alone.
pub(super) struct CaveDecor;
impl GenerationStage for CaveDecor {
    fn name(&self) -> &'static str {
        "cave_decor"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let config = ctx.config;
        let mut rng = ctx.rng("cave-decor");
        for y in 1..ctx.floor() {
            for x in 0..ctx.width() {
                let p = TilePos::new(x, y);
                let tile = ctx.get(p);
                let cave = tile.is_open()
                    && tile.bg == config.palette.cave_wall
                    && tile.liquid() == Liquid::None;
                if !cave || ctx.is_reserved(p) {
                    continue;
                }
                let depth = y - ctx.surface[x as usize];
                for rule in &config.features.cave_decor {
                    let against = match rule.on {
                        CaveSurface::Floor => p.offset(0, 1),
                        CaveSurface::Ceiling => p.offset(0, -1),
                    };
                    let fits = (i32::from(rule.depth.0)..=i32::from(rule.depth.1)).contains(&depth)
                        && ctx.get(against).is_solid();
                    if fits && rng.below(100) < u64::from(rule.percent) {
                        ctx.put(p, Tile::decor(rule.tile).with_bg(tile.bg));
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}
