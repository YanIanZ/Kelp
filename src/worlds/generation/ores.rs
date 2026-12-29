use super::*;
use crate::base::{ComfortResult, TilePos, WeightedTable};
use crate::worlds::Tile;

/// Random-walk veins that replace rock only.
pub(super) struct Ores;
impl GenerationStage for Ores {
    fn name(&self) -> &'static str {
        "ores"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let config = ctx.config;
        let rock = config.palette.rock;
        let available = ctx.grid.tiles().iter().filter(|t| t.fg == rock).count();
        let budget = available * usize::from(config.ore_density) / 1000;
        if config.ores.is_empty() || budget == 0 {
            return Ok(());
        }
        let mut rng = ctx.rng("ores");
        let mut starts: Vec<(usize, TilePos)> = Vec::new();
        // Bounded attempts: crowded or unsuitable worlds simply get less ore.
        for _ in 0..budget * 4 {
            if ctx.placed >= budget {
                break;
            }
            let p = TilePos::new(
                rng.range(0..=ctx.width() - 1),
                rng.range(0..=ctx.floor() - 1),
            );
            if ctx.get(p).fg != rock {
                continue;
            }
            let depth = p.y - ctx.surface[p.x as usize];
            let biome = ctx.biomes[p.x as usize];
            let candidates = config.ores.iter().enumerate().filter(|(_, o)| {
                (i32::from(o.depth.0)..=i32::from(o.depth.1)).contains(&depth)
                    && (o.biomes.is_empty() || o.biomes.contains(&biome))
            });
            let Ok(table) = WeightedTable::new(candidates.map(|(i, o)| (o.weight, i))) else {
                continue;
            };
            let index = *table.pick(&mut rng);
            let rule = &config.ores[index];
            let near = |q: &TilePos| q.chebyshev(p) < u32::from(rule.spacing);
            if starts.iter().any(|(i, q)| *i == index && near(q)) {
                continue;
            }
            starts.push((index, p));
            let size = rng.range(i32::from(rule.vein.0)..=i32::from(rule.vein.1)) as usize;
            let mut at = p;
            let mut placed = 0;
            for _ in 0..size * 3 {
                if placed >= size || ctx.placed >= budget {
                    break;
                }
                let old = ctx.get(at);
                if old.fg == rock && !ctx.is_reserved(at) {
                    ctx.put(at, Tile::solid(rule.tile).with_bg(old.bg));
                    placed += 1;
                }
                at = at.neighbors()[rng.below(4) as usize];
            }
        }
        Ok(())
    }
}
