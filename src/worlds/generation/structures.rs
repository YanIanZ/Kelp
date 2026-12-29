use super::*;
use crate::base::{ComfortError, ComfortResult, TileId, TilePos, TileRect, WeightedTable};
use crate::worlds::{Liquid, Stamp, Tile, TileFlags};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Data-driven structure. `#` places the solid block mapped to it, and so on for
/// each legend character. A space keeps the terrain and `.` clears it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructureRule {
    pub name: String,
    /// Alternative layouts, one of which is chosen per placement.
    pub variants: Vec<Vec<String>>,
    pub solid: BTreeMap<char, TileId>,
    #[serde(default)]
    pub decor: BTreeMap<char, TileId>,
    pub weight: u32,
    /// Attempts per 100 columns.
    pub rate: u8,
    pub max: u16,
    /// Free columns between this and any other structure.
    pub spacing: u16,
    /// Largest height difference of the ground below.
    pub slope: u8,
    /// Buried at random depth instead of standing on the surface.
    #[serde(default)]
    pub underground: bool,
    #[serde(default)]
    pub biomes: Vec<Biome>,
    #[serde(default)]
    pub mirror: bool,
    /// Tiles players cannot break.
    #[serde(default)]
    pub protected: bool,
}

impl StructureRule {
    fn stamps(&self) -> ComfortResult<Vec<Stamp>> {
        self.variants
            .iter()
            .map(|rows| {
                let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
                Stamp::from_rows(&rows, |c| {
                    let tile = if c == '.' {
                        Tile::AIR
                    } else if let Some(t) = self.solid.get(&c) {
                        Tile::solid(*t)
                    } else {
                        Tile::decor(*self.decor.get(&c)?)
                    };
                    Some(if self.protected {
                        tile.with_flag(TileFlags::PROTECTED)
                    } else {
                        tile
                    })
                })
            })
            .collect()
    }
    pub(super) fn validate(&self) -> ComfortResult<()> {
        let small = |s: &Stamp| s.dimensions().width() <= 64 && s.dimensions().height() <= 64;
        if self.variants.is_empty() || self.weight == 0 || !self.stamps()?.iter().all(small) {
            return Err(ComfortError::config(format!(
                "structure '{}' is invalid",
                self.name
            )));
        }
        Ok(())
    }
}

pub(super) struct Structures;
impl GenerationStage for Structures {
    fn name(&self) -> &'static str {
        "structures"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let rules = &ctx.config.structures;
        if rules.is_empty() {
            return Ok(());
        }
        let stamps = rules
            .iter()
            .map(StructureRule::stamps)
            .collect::<ComfortResult<Vec<_>>>()?;
        let table = WeightedTable::new(rules.iter().enumerate().map(|(i, r)| (r.weight, i)))?;
        let attempts: i32 = rules.iter().map(|r| ctx.per_columns(r.rate).max(1)).sum();
        let mut rng = ctx.rng("structures");
        let mut placed = vec![0u16; rules.len()];
        for _ in 0..attempts * 4 {
            let i = *table.pick(&mut rng);
            let rule = &rules[i];
            if placed[i] >= rule.max {
                continue;
            }
            let Some(stamp) = rng.pick(&stamps[i]) else {
                continue;
            };
            let stamp = if rule.mirror && rng.below(2) == 0 {
                stamp.mirrored()
            } else {
                stamp.clone()
            };
            let (w, h) = (
                i32::from(stamp.dimensions().width()),
                i32::from(stamp.dimensions().height()),
            );
            if w >= ctx.width() {
                continue;
            }
            let x = rng.range(0..=ctx.width() - w);
            let Some(y) = site(ctx, rule, &mut rng, x, w, h) else {
                continue;
            };
            let area = TileRect::new(TilePos::new(x, y), w as u32, h as u32);
            let clear = area.inflate(u32::from(rule.spacing));
            if ctx.reserved.iter().any(|r| r.intersects(&clear)) {
                continue;
            }
            for (p, tile) in stamp.place(area.min) {
                let bg = ctx.get(p).bg;
                ctx.put(
                    p,
                    if tile.bg.is_air() {
                        tile.with_bg(bg)
                    } else {
                        tile
                    },
                );
            }
            // Fill gaps between the base and sloping ground.
            if !rule.underground {
                for cx in x..x + w {
                    let ground = ctx.surface[cx as usize];
                    let (_, below) = ctx.biomes[cx as usize].ground(&ctx.config.palette);
                    for fy in y + h..ground {
                        ctx.put(TilePos::new(cx, fy), Tile::solid(below));
                    }
                    ctx.surface[cx as usize] = ground.min(y + h);
                }
            }
            ctx.reserved.push(area);
            placed[i] += 1;
        }
        for (rule, n) in rules.iter().zip(placed) {
            ctx.notes.push(format!("structure {}: {n}", rule.name));
        }
        Ok(())
    }
}

/// Top row for a structure at column `x`, if the ground there is suitable.
fn site(
    ctx: &GenerationContext,
    rule: &StructureRule,
    rng: &mut crate::base::GameRng,
    x: i32,
    w: i32,
    h: i32,
) -> Option<i32> {
    let columns = x as usize..(x + w) as usize;
    if !rule.biomes.is_empty()
        && !ctx.biomes[columns.clone()]
            .iter()
            .all(|b| rule.biomes.contains(b))
    {
        return None;
    }
    // Leave the entrance free.
    let center = ctx.width() / 2;
    if (x - 6..x + w + 6).contains(&center) {
        return None;
    }
    let (high, low) = (
        ctx.surface[columns.clone()].iter().min()?,
        ctx.surface[columns].iter().max()?,
    );
    if rule.underground {
        let (top, bottom) = (low + 6, ctx.floor() - h);
        return (top <= bottom).then(|| rng.range(top..=bottom));
    }
    let y = high - h;
    let dry = (x..x + w).all(|cx| {
        ctx.get(TilePos::new(cx, ctx.surface[cx as usize] - 1))
            .liquid()
            == Liquid::None
    });
    (low - high <= i32::from(rule.slope) && *low < ctx.floor() && y > 2 && dry).then_some(y)
}
