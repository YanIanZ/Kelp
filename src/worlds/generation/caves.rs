use super::*;
use crate::base::{ComfortResult, TilePos, Vec2};
use crate::worlds::Tile;

pub(super) struct Caves;
impl GenerationStage for Caves {
    fn name(&self) -> &'static str {
        "caves"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let Some(c) = &ctx.config.caves else {
            return Ok(());
        };
        cellular(ctx, c);
        let mut rng = ctx.rng("tunnels");
        for _ in 0..ctx.per_columns(c.tunnels) {
            let start = underground(ctx, c, &mut rng);
            tunnel(ctx, c, &mut rng, start, 60, true);
        }
        let mut rng = ctx.rng("chambers");
        for _ in 0..ctx.per_columns(c.chambers) {
            let center = underground(ctx, c, &mut rng);
            let (rx, ry) = (rng.range(4..=9), rng.range(2..=4));
            carve(ctx, c, center, rx, ry);
        }
        Ok(())
    }
}

fn allowed(ctx: &GenerationContext, c: &CaveConfig, p: TilePos) -> bool {
    if p.x < 0 || p.x >= ctx.width() || p.y >= ctx.floor() || ctx.is_reserved(p) {
        return false;
    }
    let depth = p.y - ctx.surface[p.x as usize];
    depth >= i32::from(c.min_depth) && c.max_depth.is_none_or(|m| depth <= i32::from(m))
}

fn open(ctx: &mut GenerationContext, c: &CaveConfig, p: TilePos) {
    if allowed(ctx, c, p) && ctx.get(p).is_solid() {
        ctx.put(p, Tile::AIR.with_bg(ctx.config.palette.cave_wall));
    }
}

fn carve(ctx: &mut GenerationContext, c: &CaveConfig, center: TilePos, rx: i32, ry: i32) {
    for dy in -ry..=ry {
        for dx in -rx..=rx {
            if dx * dx * ry * ry + dy * dy * rx * rx <= rx * rx * ry * ry {
                open(ctx, c, center.offset(dx, dy));
            }
        }
    }
}

fn underground(ctx: &GenerationContext, c: &CaveConfig, rng: &mut crate::base::GameRng) -> TilePos {
    let x = rng.range(0..=ctx.width() - 1);
    let top = ctx.surface[x as usize] + i32::from(c.min_depth);
    TilePos::new(x, rng.range(top..=ctx.floor() - 1))
}

/// Random noise smoothed by neighbour counting into rounded pockets.
fn cellular(ctx: &mut GenerationContext, c: &CaveConfig) {
    if c.density == 0 {
        return;
    }
    let (w, h) = (ctx.width() as usize, ctx.height() as usize);
    let mut rng = ctx.rng("cellular");
    // About 12 points of density are lost to smoothing at this rule.
    let fill = u64::from(c.density) + 12;
    let mut cells: Vec<bool> = (0..w * h).map(|_| rng.below(100) < fill).collect();
    let mut next = cells.clone();
    for _ in 0..4 {
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let i = y * w + x;
                let count: u8 = [
                    i - w - 1,
                    i - w,
                    i - w + 1,
                    i - 1,
                    i,
                    i + 1,
                    i + w - 1,
                    i + w,
                    i + w + 1,
                ]
                .iter()
                .map(|&n| u8::from(cells[n]))
                .sum();
                next[i] = count >= 5;
            }
        }
        std::mem::swap(&mut cells, &mut next);
    }
    for (i, hollow) in cells.into_iter().enumerate() {
        if hollow {
            open(ctx, c, TilePos::new((i % w) as i32, (i / w) as i32));
        }
    }
}

/// Walks with inertia. May fork once into a shorter branch.
fn tunnel(
    ctx: &mut GenerationContext,
    c: &CaveConfig,
    rng: &mut crate::base::GameRng,
    start: TilePos,
    steps: u32,
    fork: bool,
) {
    let mut at = start.center();
    let mut heading = Vec2::new(if rng.below(2) == 0 { -1.0 } else { 1.0 }, 0.0);
    for step in 0..steps {
        let turn = Vec2::new(rng.unit() - 0.5, (rng.unit() - 0.5) * 0.8);
        heading = (heading + turn * 0.7).clamp_length(1.0);
        at = at + heading;
        carve(ctx, c, at.tile(), 2, 1 + rng.range(0..=1));
        if fork && step == steps / 2 {
            tunnel(ctx, c, rng, at.tile(), steps / 2, false);
        }
    }
}
