use super::*;
use crate::base::{
    ComfortError, ComfortResult, Dimensions, GameRng, Seed, TilePos, TileRect, WorldId,
};
use crate::worlds::{Tile, TileGrid, World};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// Increase whenever output for an existing seed and configuration changes.
pub const GENERATOR_VERSION: u32 = 1;

/// Working state shared by all stages.
pub struct GenerationContext<'a> {
    pub config: &'a GenerationConfig,
    pub seed: Seed,
    pub grid: TileGrid,
    /// First ground row per column. Equal to the height where there is none.
    pub surface: Vec<i32>,
    pub biomes: Vec<Biome>,
    /// Areas later stages must leave alone.
    pub reserved: Vec<TileRect>,
    pub spawn: Option<TilePos>,
    /// Tiles or objects placed by the current stage.
    pub placed: usize,
    pub notes: Vec<String>,
}

impl GenerationContext<'_> {
    pub fn width(&self) -> i32 {
        i32::from(self.config.dimensions.width())
    }
    pub fn height(&self) -> i32 {
        i32::from(self.config.dimensions.height())
    }
    /// First row of indestructible ground.
    pub fn floor(&self) -> i32 {
        self.height() - i32::from(self.config.terrain.bedrock_rows)
    }
    /// Row for a percentage of the height.
    pub fn row(&self, percent: u8) -> i32 {
        self.height() * i32::from(percent) / 100
    }
    pub fn rng(&self, label: &str) -> GameRng {
        self.seed.derive(label).rng()
    }
    pub fn get(&self, p: TilePos) -> Tile {
        self.grid.get(p).unwrap_or(Tile::AIR)
    }
    /// Writes inside the world and ignores the rest.
    pub fn put(&mut self, p: TilePos, tile: Tile) {
        if self.grid.set(p, tile).is_ok() {
            self.placed += 1;
        }
    }
    pub fn is_reserved(&self, p: TilePos) -> bool {
        self.reserved.iter().any(|r| r.contains(p))
    }
    /// Number of features for a rate per 100 columns.
    pub fn per_columns(&self, rate: u8) -> i32 {
        (self.width() * i32::from(rate)).div_euclid(100)
    }
}

/// One independently testable step.
pub trait GenerationStage: Send + Sync {
    fn name(&self) -> &'static str;
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()>;
}

#[derive(Clone, Debug, Serialize)]
pub struct StageReport {
    pub name: &'static str,
    pub micros: u64,
    pub placed: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct GenerationReport {
    pub seed: u64,
    pub generator_version: u32,
    pub terrain_hash: String,
    pub stages: Vec<StageReport>,
    pub solid_percent: u32,
    pub notes: Vec<String>,
}

#[derive(Debug)]
pub struct Generated {
    pub world: World,
    pub report: GenerationReport,
}

/// Configures and runs the pipeline. Features are off until enabled.
pub struct WorldGenerator {
    id: String,
    seed: Seed,
    size: (u16, u16),
    preset: TerrainPreset,
    enabled: Enabled,
    config: Option<GenerationConfig>,
    extra: Vec<Box<dyn GenerationStage>>,
}

#[derive(Clone, Copy, Default)]
struct Enabled {
    caves: bool,
    ores: bool,
    liquids: bool,
    vegetation: bool,
    protection: bool,
}

impl Default for WorldGenerator {
    fn default() -> Self {
        Self::new()
    }
}

impl WorldGenerator {
    pub fn new() -> Self {
        Self {
            id: "GENERATED".into(),
            seed: Seed(0),
            size: (100, 60),
            preset: TerrainPreset::Grassland,
            enabled: Enabled::default(),
            config: None,
            extra: Vec::new(),
        }
    }
    /// World name of the result.
    pub fn world(mut self, id: &str) -> Self {
        self.id = id.into();
        self
    }
    pub fn seed(mut self, seed: u64) -> Self {
        self.seed = Seed(seed);
        self
    }
    pub fn dimensions(mut self, width: u16, height: u16) -> Self {
        self.size = (width, height);
        self
    }
    pub fn terrain(mut self, preset: TerrainPreset) -> Self {
        self.preset = preset;
        self
    }
    pub fn enable_caves(mut self) -> Self {
        self.enabled.caves = true;
        self
    }
    pub fn enable_ores(mut self) -> Self {
        self.enabled.ores = true;
        self
    }
    pub fn enable_liquids(mut self) -> Self {
        self.enabled.liquids = true;
        self
    }
    pub fn enable_vegetation(mut self) -> Self {
        self.enabled.vegetation = true;
        self
    }
    pub fn enable_spawn_protection(mut self) -> Self {
        self.enabled.protection = true;
        self
    }
    /// Everything the preset defines.
    pub fn enable_all(mut self) -> Self {
        self.enabled = Enabled {
            caves: true,
            ores: true,
            liquids: true,
            vegetation: true,
            protection: true,
        };
        self
    }
    /// Uses a complete configuration instead of preset, size and switches.
    pub fn config(mut self, config: GenerationConfig) -> Self {
        self.config = Some(config);
        self
    }
    /// Adds a stage after decoration and before the spawn is chosen.
    pub fn stage(mut self, stage: impl GenerationStage + 'static) -> Self {
        self.extra.push(Box::new(stage));
        self
    }

    fn resolve(&self) -> ComfortResult<GenerationConfig> {
        if let Some(config) = &self.config {
            return Ok(config.clone());
        }
        let mut c =
            GenerationConfig::preset(self.preset, Dimensions::new(self.size.0, self.size.1)?);
        let on = self.enabled;
        c.caves = c.caves.filter(|_| on.caves);
        c.liquids = c.liquids.filter(|_| on.liquids);
        c.vegetation = c.vegetation.filter(|_| on.vegetation);
        if !on.ores {
            c.ores.clear();
        }
        if !on.protection {
            c.spawn.protection = 0;
        }
        Ok(c)
    }

    pub fn generate(self) -> ComfortResult<Generated> {
        self.generate_with(&AtomicBool::new(false), |_, _| {})
    }

    /// Reports `(finished stages, all stages)` and stops between stages once
    /// `cancel` is set.
    pub fn generate_with(
        self,
        cancel: &AtomicBool,
        mut progress: impl FnMut(usize, usize),
    ) -> ComfortResult<Generated> {
        let config = self.resolve()?;
        config.validate()?;
        let id = WorldId::parse(&self.id)?;
        let mut stages: Vec<Box<dyn GenerationStage>> = vec![
            Box::new(terrain::Terrain),
            Box::new(terrain::Layers),
            Box::new(caves::Caves),
            Box::new(ores::Ores),
        ];
        let features = &config.features;
        if features.landscape.is_some() {
            stages.push(Box::new(landscape::Landscape));
        }
        if !features.strata.is_empty() {
            stages.push(Box::new(features::Strata));
        }
        // Before liquids, so that lava and ponds stay out of the rooms.
        if features.dungeon.is_some() {
            stages.push(Box::new(features::Dungeon));
        }
        if features.landscape.is_some() {
            stages.push(Box::new(landscape::Hollows));
        }
        stages.push(Box::new(liquids::Liquids));
        stages.push(Box::new(structures::Structures));
        if features.sky_islands.is_some() {
            stages.push(Box::new(features::SkyIslands));
        }
        stages.push(Box::new(vegetation::Vegetation));
        stages.push(Box::new(vegetation::Decoration));
        if !features.cave_decor.is_empty() {
            stages.push(Box::new(features::CaveDecor));
        }
        stages.extend(self.extra);
        stages.push(Box::new(spawn::Spawn));
        stages.push(Box::new(Validate));

        let columns = usize::from(config.dimensions.width());
        let mut ctx = GenerationContext {
            config: &config,
            seed: self.seed,
            grid: TileGrid::new(config.dimensions),
            surface: vec![i32::from(config.dimensions.height()); columns],
            biomes: vec![Biome::Grassland; columns],
            reserved: Vec::new(),
            spawn: None,
            placed: 0,
            notes: Vec::new(),
        };
        let mut reports = Vec::with_capacity(stages.len());
        for (i, stage) in stages.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(ComfortError::shutdown("world generation cancelled"));
            }
            ctx.placed = 0;
            let started = Instant::now();
            stage.run(&mut ctx)?;
            reports.push(StageReport {
                name: stage.name(),
                micros: started.elapsed().as_micros() as u64,
                placed: ctx.placed,
            });
            progress(i + 1, stages.len());
        }
        let spawn = ctx
            .spawn
            .ok_or_else(|| ComfortError::internal("no spawn was chosen"))?;
        let solid = ctx.grid.tiles().iter().filter(|t| t.is_solid()).count();
        ctx.grid.clear_dirty();
        let (grid, notes) = (ctx.grid, ctx.notes);
        let world = World::from_grid(id, grid, spawn, Some((self.seed, GENERATOR_VERSION)));
        world.validate()?;
        let report = GenerationReport {
            seed: self.seed.0,
            generator_version: GENERATOR_VERSION,
            terrain_hash: format!("{:016x}", world.terrain_hash()),
            stages: reports,
            solid_percent: (solid * 100 / world.grid().tiles().len()) as u32,
            notes,
        };
        Ok(Generated { world, report })
    }
}

/// Final invariants. A violation is a bug in a stage, so it fails generation.
struct Validate;
impl GenerationStage for Validate {
    fn name(&self) -> &'static str {
        "validate"
    }
    fn run(&self, ctx: &mut GenerationContext) -> ComfortResult<()> {
        let fail = |why: &str| Err(ComfortError::internal(format!("generated world: {why}")));
        for y in ctx.floor()..ctx.height() {
            for x in 0..ctx.width() {
                if ctx.get(TilePos::new(x, y)).fg != ctx.config.palette.bedrock {
                    return fail("bedrock is damaged");
                }
            }
        }
        let spawn = ctx.spawn.unwrap_or_default();
        if !crate::worlds::navigation::standable(&ctx.grid, spawn) {
            return fail("spawn is unsafe");
        }
        let open_with_solid_flag = ctx.grid.tiles().iter().any(|t| t.is_open() && t.is_solid());
        let flooded_block = ctx
            .grid
            .tiles()
            .iter()
            .any(|t| t.is_solid() && t.liquid() != crate::worlds::Liquid::None);
        if open_with_solid_flag || flooded_block {
            return fail("inconsistent tile");
        }
        Ok(())
    }
}
