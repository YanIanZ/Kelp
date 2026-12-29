use super::*;
use crate::base::{ComfortResult, TilePos, TileRect};
use crate::worlds::navigation::{reachable, standable};
use crate::worlds::{Tile, TileFlags};

/// Chooses the position nearest the center that is safe and well connected.
pub(super) struct Spawn;
impl GenerationStage for Spawn {
    fn name(&self) -> &'static str {
        "spawn"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let needed = usize::from(ctx.config.spawn.min_reachable);
        let center = ctx.width() / 2;
        let found = (0..ctx.width()).find_map(|i| {
            let x = center + if i % 2 == 0 { i / 2 } else { -(i + 1) / 2 };
            (3..ctx.width() - 3).contains(&x).then_some(())?;
            // Topmost footing in this column with solid ground on both sides.
            // Below any sky island, from which nobody could return.
            let top = match ctx.config.features.sky_islands {
                Some(_) => (ctx.surface[x as usize] - 1).max(3),
                None => 3,
            };
            let y = (top..ctx.floor()).find(|&y| standable(&ctx.grid, TilePos::new(x, y)))?;
            // A cave below solid ground would trap players without tools.
            let sunken = y > ctx.surface[x as usize]
                && ctx.config.terrain.style != TerrainStyle::Underground;
            if sunken {
                return None;
            }
            let p = TilePos::new(x, y);
            let stable = [-1, 1]
                .iter()
                .all(|dx| standable(&ctx.grid, p.offset(*dx, 0)));
            (stable && reachable(&ctx.grid, p, needed) >= needed).then_some(p)
        });
        let spawn = match found {
            Some(p) => p,
            None => {
                ctx.notes.push("spawn: built fallback platform".into());
                platform(ctx, center)
            }
        };
        // Decoration at the entrance is replaced by the exit.
        let exit = Tile::decor(ctx.config.palette.exit)
            .with_flag(TileFlags::INTERACTABLE)
            .with_flag(TileFlags::PROTECTED);
        let bg = ctx.get(spawn).bg;
        ctx.put(spawn, exit.with_bg(bg));
        let ground = spawn.offset(0, 1);
        ctx.put(ground, ctx.get(ground).with_flag(TileFlags::PROTECTED));
        let radius = i32::from(ctx.config.spawn.protection);
        if radius > 0 {
            let side = 2 * radius as u32 + 1;
            for p in TileRect::new(spawn.offset(-radius, -radius), side, side).iter() {
                if ctx.grid.get(p).is_some() {
                    ctx.put(p, ctx.get(p).with_flag(TileFlags::PROTECTED));
                }
            }
        }
        ctx.spawn = Some(spawn);
        Ok(())
    }
}

/// Deterministic last resort for worlds without a suitable place.
fn platform(ctx: &mut GenerationContext, x: i32) -> TilePos {
    // A raft if there is a sea, otherwise at ground level.
    let sea = ctx.config.liquids.as_ref().and_then(|l| l.sea_level);
    let y = ctx
        .row(sea.unwrap_or(ctx.config.terrain.ground))
        .clamp(4, ctx.floor() - 2);
    let stone = Tile::solid(ctx.config.palette.rock);
    for dx in -6..=6 {
        for up in 1..=3 {
            let p = TilePos::new(x + dx, y - up);
            let bg = ctx.get(p).bg;
            ctx.put(p, Tile::AIR.with_bg(bg));
        }
        ctx.put(TilePos::new(x + dx, y), stone);
    }
    TilePos::new(x, y - 1)
}
