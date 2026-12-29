use super::*;
use crate::base::{ComfortResult, TilePos};
use crate::worlds::{Liquid, Tile};

pub(super) struct Liquids;
impl GenerationStage for Liquids {
    fn name(&self) -> &'static str {
        "liquids"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let Some(l) = &ctx.config.liquids else {
            return Ok(());
        };
        if let Some(sea) = l.sea_level {
            sea_and_beaches(ctx, ctx.row(sea));
        }
        ponds(ctx, l.ponds);
        rivers(ctx, l.rivers);
        let lava_top = ctx.floor() - ctx.row(l.lava_depth);
        if l.lava_depth > 0 {
            for y in lava_top..ctx.floor() {
                for x in 0..ctx.width() {
                    let p = TilePos::new(x, y);
                    // Only caves: never the open surface.
                    if ctx.get(p).is_open() && y > ctx.surface[x as usize] && !ctx.is_reserved(p) {
                        ctx.put(p, ctx.get(p).with_liquid(Liquid::Lava(15)));
                    }
                }
            }
        }
        Ok(())
    }
}

fn sea_and_beaches(ctx: &mut GenerationContext, level: i32) {
    let sand = ctx.config.palette.sand;
    for x in 0..ctx.width() {
        let ground = ctx.surface[x as usize];
        for y in level..ground {
            let p = TilePos::new(x, y);
            if ctx.get(p).is_open() {
                ctx.put(p, ctx.get(p).with_liquid(Liquid::Water(15)));
            }
        }
        if ground >= level - 2 && ctx.biomes[x as usize] != Biome::Swamp {
            for y in ground..ground + 3 {
                let p = TilePos::new(x, y);
                let old = ctx.get(p);
                if old.is_solid() && y < ctx.floor() {
                    ctx.put(p, Tile::solid(sand).with_bg(old.bg));
                }
            }
        }
    }
}

/// Bowls dug into flat stretches, away from the center.
fn ponds(ctx: &mut GenerationContext, rate: u8) {
    let mut rng = ctx.rng("ponds");
    let center = ctx.width() / 2;
    for _ in 0..ctx.per_columns(rate) {
        let half = rng.range(3..=6);
        let cx = rng.range(half + 1..=ctx.width() - half - 2);
        if (cx - center).abs() < half + 10 {
            continue;
        }
        // The rim must hold the water, so take the lowest column as the level.
        let columns = cx - half - 1..=cx + half + 1;
        let level = columns
            .clone()
            .map(|x| ctx.surface[x as usize])
            .max()
            .unwrap_or(0);
        let highest = columns.map(|x| ctx.surface[x as usize]).min().unwrap_or(0);
        if level - highest > 2 || level + 5 >= ctx.floor() {
            continue;
        }
        for x in cx - half..=cx + half {
            let depth = 1 + (half - (x - cx).abs()) / 2;
            let basin = (level..=level + depth).all(|y| ctx.get(TilePos::new(x, y)).is_solid());
            if !basin {
                continue;
            }
            for y in ctx.surface[x as usize]..level {
                ctx.put(TilePos::new(x, y), Tile::AIR);
            }
            for y in level..level + depth {
                ctx.put(TilePos::new(x, y), Tile::AIR.with_liquid(Liquid::Water(15)));
            }
            ctx.surface[x as usize] = level + depth;
        }
    }
}

/// Wide, shallow channels with a sandy bed, cut across uneven ground. A river is
/// only dug where its whole bed and both banks hold water.
fn rivers(ctx: &mut GenerationContext, rate: u8) {
    if rate == 0 {
        return;
    }
    let mut rng = ctx.rng("rivers");
    let (center, sand) = (ctx.width() / 2, ctx.config.palette.sand);
    let wanted = ctx.per_columns(rate).max(1);
    let mut taken: Vec<(i32, i32)> = Vec::new();
    for _ in 0..wanted * 8 {
        if taken.len() as i32 >= wanted {
            break;
        }
        let (half, deep) = (rng.range(8..=14), rng.range(2..=4));
        if ctx.width() <= 2 * half + 6 {
            continue;
        }
        let cx = rng.range(half + 2..=ctx.width() - half - 3);
        let (left, right) = (cx - half, cx + half);
        let near = |(a, b): &(i32, i32)| left <= b + 6 && right >= a - 6;
        if (cx - center).abs() < half + 10 || taken.iter().any(near) {
            continue;
        }
        let columns = left - 1..=right + 1;
        let heights = columns.clone().map(|x| ctx.surface[x as usize]);
        let level = heights.clone().max().unwrap_or(0);
        if level - heights.min().unwrap_or(0) > 5 || level + deep + 1 >= ctx.floor() {
            continue;
        }
        let holds = columns.clone().all(|x| {
            (level..=level + deep).all(|y| {
                let p = TilePos::new(x, y);
                ctx.get(p).is_solid() && !ctx.is_reserved(p)
            })
        });
        if !holds {
            continue;
        }
        for x in left..=right {
            for y in ctx.surface[x as usize]..level {
                ctx.put(TilePos::new(x, y), Tile::AIR);
            }
            let depth = deep.min(1 + (half - (x - cx).abs()) / 2);
            for y in level..level + depth {
                ctx.put(TilePos::new(x, y), Tile::AIR.with_liquid(Liquid::Water(15)));
            }
            let bed = TilePos::new(x, level + depth);
            let bg = ctx.get(bed).bg;
            ctx.put(bed, Tile::solid(sand).with_bg(bg));
            ctx.surface[x as usize] = level + depth;
        }
        taken.push((left, right));
    }
    ctx.notes.push(format!("rivers: {}", taken.len()));
}
