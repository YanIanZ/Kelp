use super::*;
use crate::base::{ComfortResult, GameRng, TileId, TilePos};
use crate::worlds::{Liquid, Tile, TileFlags};

/// Ground rows where something can grow: solid, dry and open to the sky side.
fn plots(ctx: &GenerationContext) -> Vec<TilePos> {
    (0..ctx.width())
        .filter_map(|x| {
            let ground = TilePos::new(x, ctx.surface[x as usize]);
            let above = ground.offset(0, -1);
            let fertile = ctx.get(ground).is_solid()
                && ctx.get(above).is_open()
                && ctx.get(above).liquid() == Liquid::None
                && !ctx.is_reserved(above)
                && !ctx.get(ground).has(TileFlags::PROTECTED);
            (fertile && above.y > 2).then_some(above)
        })
        .collect()
}

/// Trees and cacti, spaced so that crowns do not merge into a wall.
pub(super) struct Vegetation;
impl GenerationStage for Vegetation {
    fn name(&self) -> &'static str {
        "vegetation"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let Some(v) = &ctx.config.vegetation else {
            return Ok(());
        };
        let mut rng = ctx.rng("trees");
        let center = ctx.width() / 2;
        let mut last = -10;
        for foot in plots(ctx) {
            let biome = ctx.biomes[foot.x as usize];
            let rate = u64::from(biome.plants().0) * u64::from(v.trees) / 100;
            if foot.x - last < 4 || (foot.x - center).abs() < 4 || rng.below(100) >= rate {
                continue;
            }
            last = foot.x;
            if biome == Biome::Desert {
                cactus(ctx, &mut rng, foot);
            } else {
                tree(ctx, &mut rng, foot, biome == Biome::Jungle);
            }
        }
        Ok(())
    }
}

/// Plants are background decoration that players walk through.
fn grow(ctx: &mut GenerationContext, p: TilePos, id: TileId) -> bool {
    let old = ctx.get(p);
    let free = ctx.grid.get(p).is_some()
        && old.is_open()
        && old.liquid() == Liquid::None
        && !ctx.is_reserved(p);
    if free {
        ctx.put(p, Tile::decor(id).with_bg(old.bg));
    }
    free
}

fn tree(ctx: &mut GenerationContext, rng: &mut GameRng, foot: TilePos, tall: bool) {
    let height = if tall {
        rng.range(6..=10)
    } else {
        rng.range(4..=6)
    };
    let (trunk, leaves) = (ctx.config.palette.trunk, ctx.config.palette.leaves);
    if foot.y - height < 3 {
        return;
    }
    for i in 0..height {
        if !grow(ctx, foot.offset(0, -i), trunk) {
            return;
        }
    }
    let crown = foot.offset(0, -height);
    for dy in -1..=1 {
        let half = if dy == -1 { 1 } else { 2 };
        for dx in -half..=half {
            grow(ctx, crown.offset(dx, dy), leaves);
        }
    }
}

fn cactus(ctx: &mut GenerationContext, rng: &mut GameRng, foot: TilePos) {
    let id = ctx.config.palette.cactus;
    for i in 0..rng.range(2..=4) {
        if !grow(ctx, foot.offset(0, -i), id) {
            return;
        }
    }
}

/// Flowers, shrubs and boulders.
pub(super) struct Decoration;
impl GenerationStage for Decoration {
    fn name(&self) -> &'static str {
        "decoration"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let Some(v) = &ctx.config.vegetation else {
            return Ok(());
        };
        let palette = &ctx.config.palette;
        let mut rng = ctx.rng("plants");
        for p in plots(ctx) {
            let biome = ctx.biomes[p.x as usize];
            let rate = u64::from(biome.plants().1) * u64::from(v.plants) / 100;
            let roll = rng.below(100);
            let id = if roll < rate {
                match rng.below(3) {
                    0 => rng.pick(&palette.flowers).copied().unwrap_or(palette.shrub),
                    _ => palette.shrub,
                }
            } else if roll >= 97 {
                palette.boulder
            } else {
                continue;
            };
            grow(ctx, p, id);
        }
        Ok(())
    }
}
