//! Measurements of a world, to judge generation settings and to choose seeds.
use super::generation::{Generated, GenerationConfig, WorldGenerator};
use super::{navigation, Liquid, World};
use crate::base::{ComfortError, ComfortResult, TileId};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Survey {
    pub tiles: usize,
    pub solid: usize,
    /// Open tiles with a background, which is how caves and rooms look.
    pub covered: usize,
    pub water: usize,
    pub lava: usize,
    /// Safe places to stand.
    pub footings: usize,
    /// Footings a player can walk to from the spawn without tools.
    pub reachable: usize,
    /// Size of the largest connected area without solid tiles.
    pub largest_opening: usize,
    pub blocks: BTreeMap<u16, usize>,
}

impl Survey {
    pub fn of(world: &World) -> Self {
        let grid = world.grid();
        let count =
            |f: &dyn Fn(super::Tile) -> bool| grid.tiles().iter().filter(|t| f(**t)).count();
        let mut blocks = BTreeMap::new();
        for tile in grid.tiles().iter().filter(|t| !t.is_open()) {
            *blocks.entry(tile.fg.0).or_default() += 1;
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut largest_opening = 0;
        for (p, tile) in grid.iter() {
            if tile.is_solid() || seen.contains(&p) {
                continue;
            }
            // The limit is the whole world, so this cannot fail.
            let area = grid
                .flood(p, grid.tiles().len(), |t| !t.is_solid())
                .unwrap_or_default();
            largest_opening = largest_opening.max(area.len());
            seen.extend(area);
        }
        Self {
            tiles: grid.tiles().len(),
            solid: count(&|t| t.is_solid()),
            covered: count(&|t| t.is_open() && !t.bg.is_air()),
            water: count(&|t| matches!(t.liquid(), Liquid::Water(_))),
            lava: count(&|t| matches!(t.liquid(), Liquid::Lava(_))),
            footings: grid
                .iter()
                .filter(|(p, _)| navigation::standable(grid, *p))
                .count(),
            reachable: if navigation::standable(grid, world.spawn()) {
                navigation::reachable(grid, world.spawn(), usize::MAX)
            } else {
                0
            },
            largest_opening,
            blocks,
        }
    }
    pub fn count(&self, tile: TileId) -> usize {
        self.blocks.get(&tile.0).copied().unwrap_or(0)
    }
}

/// First of `attempts` consecutive seeds whose world is accepted.
pub fn find_seed(
    config: &GenerationConfig,
    first: u64,
    attempts: u32,
    accept: impl Fn(&Survey) -> bool,
) -> ComfortResult<(u64, Generated)> {
    for seed in (0..u64::from(attempts)).map(|n| first.wrapping_add(n)) {
        let made = WorldGenerator::new()
            .seed(seed)
            .config(config.clone())
            .generate()?;
        if accept(&Survey::of(&made.world)) {
            return Ok((seed, made));
        }
    }
    Err(ComfortError::not_found(format!(
        "no suitable seed in {attempts} attempts"
    )))
}
