use super::noise::{fractal, perlin, simplex, warp};
use super::*;
use crate::base::{ComfortResult, TilePos};
use crate::worlds::Tile;

/// Chooses biomes and the ground line, then fills everything below with rock.
pub(super) struct Terrain;
impl GenerationStage for Terrain {
    fn name(&self) -> &'static str {
        "terrain"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        biomes(ctx);
        let rock = Tile::solid(ctx.config.palette.rock).with_bg(ctx.config.palette.cave_wall);
        let t = &ctx.config.terrain;
        match t.style {
            TerrainStyle::Empty => {}
            TerrainStyle::Floating => floating(ctx, rock),
            _ => {
                ctx.surface = match &ctx.config.features.landscape {
                    Some(l) if t.style == TerrainStyle::Surface => landscape::heights(ctx, l),
                    _ => heights(ctx),
                };
                for x in 0..ctx.width() {
                    for y in ctx.surface[x as usize]..ctx.height() {
                        ctx.put(TilePos::new(x, y), rock);
                    }
                }
                if t.style == TerrainStyle::Underground {
                    hollow(ctx);
                }
            }
        }
        Ok(())
    }
}

fn biomes(ctx: &mut GenerationContext) {
    if let Some(biome) = ctx.config.terrain.biome {
        ctx.biomes.fill(biome);
        return;
    }
    let (hot, wet) = (ctx.seed.derive("temperature"), ctx.seed.derive("moisture"));
    let mut dither = ctx.rng("biome-edge");
    for x in 0..ctx.width() {
        // Sampling at a jittered column blends neighbouring biomes.
        let at = (x + dither.range(-3..=3)) as f32;
        let climate = |seed| (fractal(perlin, seed, at / 55.0, 0.5, 2) * 2.0).clamp(-1.0, 1.0);
        ctx.biomes[x as usize] = Biome::from_climate(climate(hot), climate(wet));
    }
}

fn heights(ctx: &GenerationContext) -> Vec<i32> {
    let t = &ctx.config.terrain;
    let (width, center) = (ctx.width(), ctx.width() / 2);
    let seed = ctx.seed.derive("height");
    let (ground, relief) = (ctx.row(t.ground), ctx.row(t.relief) as f32);
    let scale = f32::from(t.hill_width);
    (0..width)
        .map(|x| {
            let n = fractal(perlin, seed, x as f32 / scale, 0.37, 4);
            let offset = match t.style {
                TerrainStyle::Underground => return 0,
                TerrainStyle::Canyon => {
                    // Terraced walls: distance from the center in quarter steps.
                    let reach = (width as f32 / 3.0).max(1.0);
                    let depth =
                        1.0 - ((x - center).abs() as f32 / reach + n * 0.35).clamp(0.0, 1.0);
                    (depth * 4.0).ceil() / 4.0 * relief + n * 2.0
                }
                TerrainStyle::Islands => -(n * 1.6).clamp(-1.0, 1.0) * relief,
                _ => -(n * 2.2).clamp(-1.0, 1.0) * relief,
            };
            // Flatten towards the center to leave room for the entrance.
            let calm = match t.style {
                TerrainStyle::Surface => (((x - center).abs() as f32 - 3.0) / 8.0).clamp(0.0, 1.0),
                _ => 1.0,
            };
            (ground + (offset * calm) as i32).clamp(6, ctx.floor() - 2)
        })
        .collect()
}

fn floating(ctx: &mut GenerationContext, rock: Tile) {
    let seed = ctx.seed.derive("islands");
    let (w, h) = (ctx.width(), ctx.height());
    for x in 0..w {
        for y in 8..h - 6 {
            let (sx, sy) = warp(seed, x as f32 / 30.0, y as f32 / 14.0, 0.35);
            // Fade out near the top and bottom edges.
            let edge = ((y - 8).min(h - 6 - y) as f32 / 6.0).clamp(0.0, 1.0);
            if fractal(simplex, seed, sx, sy, 3) * edge > 0.2 {
                ctx.put(TilePos::new(x, y), rock);
                let top = &mut ctx.surface[x as usize];
                *top = (*top).min(y);
            }
        }
    }
}

/// Clears a room for the spawn, since the whole world is rock.
fn hollow(ctx: &mut GenerationContext) {
    let center = TilePos::new(ctx.width() / 2, ctx.row(ctx.config.terrain.ground));
    let air = Tile::AIR.with_bg(ctx.config.palette.cave_wall);
    let (rx, ry) = (9, 4);
    for dx in -rx..=rx {
        for dy in -ry..=0 {
            if dx * dx * ry * ry + dy * dy * rx * rx <= rx * rx * ry * ry {
                ctx.put(center.offset(dx, dy), air);
            }
        }
    }
    ctx.reserved.push(crate::base::TileRect::new(
        center.offset(-rx, 1),
        2 * rx as u32 + 1,
        2,
    ));
}

/// Replaces rock near the surface with the biome's ground, then adds bedrock.
pub(super) struct Layers;
impl GenerationStage for Layers {
    fn name(&self) -> &'static str {
        "layers"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let t = &ctx.config.terrain;
        let palette = &ctx.config.palette;
        let mut rng = ctx.rng("soil");
        let wall = palette.cave_wall;
        let depth = (i32::from(t.soil_depth.0), i32::from(t.soil_depth.1));
        for x in 0..ctx.width() {
            let (top, below) = ctx.biomes[x as usize].ground(palette);
            let soil = rng.range(depth.0..=depth.1);
            // Counts ground since the last open tile, so floating islands and
            // overhangs get their own soil.
            let mut since = 0;
            for y in 0..ctx.floor() {
                let p = TilePos::new(x, y);
                if !ctx.get(p).is_solid() {
                    since = 0;
                    continue;
                }
                since += 1;
                if t.style == TerrainStyle::Underground {
                    continue;
                }
                if since == 1 {
                    ctx.put(p, Tile::solid(top));
                } else if since <= soil {
                    ctx.put(p, Tile::solid(below).with_bg(wall));
                }
            }
            for y in ctx.floor()..ctx.height() {
                ctx.put(TilePos::new(x, y), Tile::solid(palette.bedrock));
            }
        }
        Ok(())
    }
}
