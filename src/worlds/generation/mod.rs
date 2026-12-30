//! Deterministic procedural generation.
//!
//! ```
//! use kelp_server::worlds::generation::{TerrainPreset, WorldGenerator};
//! let made = WorldGenerator::new()
//!     .seed(12345)
//!     .dimensions(100, 60)
//!     .terrain(TerrainPreset::Grassland)
//!     .enable_caves()
//!     .enable_ores()
//!     .enable_vegetation()
//!     .enable_spawn_protection()
//!     .generate()?;
//! assert_eq!(made.world.dimensions().area(), 6000);
//! # Ok::<(), kelp_server::base::ComfortError>(())
//! ```
mod biome;
mod caves;
mod config;
mod features;
mod landscape;
mod liquids;
pub mod noise;
mod ores;
mod palette;
mod pipeline;
mod spawn;
mod structures;
mod terrain;
mod vegetation;

pub use biome::Biome;
pub use config::{
    CaveConfig, GenerationConfig, LiquidConfig, OreRule, SpawnConfig, TerrainConfig, TerrainPreset,
    TerrainStyle, VegetationConfig,
};
pub use features::{
    CaveDecorRule, CaveSurface, DungeonConfig, FeatureConfig, SkyIslandConfig, StrataRule,
};
pub use landscape::LandscapeConfig;
pub use palette::Palette;
pub use pipeline::{
    Generated, GenerationContext, GenerationReport, GenerationStage, StageReport, WorldGenerator,
    GENERATOR_VERSION,
};
pub use structures::StructureRule;
