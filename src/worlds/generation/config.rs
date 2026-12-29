use super::{Biome, FeatureConfig, Palette, StructureRule};
use crate::base::{ComfortError, ComfortResult, Dimensions, TileId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerrainPreset {
    Grassland,
    Flat,
    Empty,
    Forest,
    Jungle,
    Desert,
    Snow,
    Ocean,
    Islands,
    FloatingIslands,
    Mountains,
    Underground,
    Volcanic,
    Swamp,
    Canyon,
    /// Climate-driven mixture of biomes.
    Varied,
}

impl TerrainPreset {
    pub const ALL: [Self; 16] = [
        Self::Grassland,
        Self::Flat,
        Self::Empty,
        Self::Forest,
        Self::Jungle,
        Self::Desert,
        Self::Snow,
        Self::Ocean,
        Self::Islands,
        Self::FloatingIslands,
        Self::Mountains,
        Self::Underground,
        Self::Volcanic,
        Self::Swamp,
        Self::Canyon,
        Self::Varied,
    ];
    /// Name used in files and on the command line.
    pub fn name(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }
    pub fn parse(name: &str) -> ComfortResult<Self> {
        serde_json::from_value(name.into())
            .map_err(|_| ComfortError::validation(format!("unknown terrain preset '{name}'")))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerrainStyle {
    Empty,
    /// A height map: flat, hilly or mountainous depending on `relief`.
    Surface,
    /// Land that falls below sea level at regular intervals.
    Islands,
    /// Separate masses in the air, without ground.
    Floating,
    /// A deep, terraced cut around the center.
    Canyon,
    /// Rock up to the top with a hollow around the spawn.
    Underground,
}

/// Heights are percentages of the world height, measured from the top.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainConfig {
    pub style: TerrainStyle,
    pub ground: u8,
    /// Largest deviation from `ground`.
    pub relief: u8,
    /// Width in tiles of a typical hill.
    pub hill_width: u16,
    pub soil_depth: (u8, u8),
    pub bedrock_rows: u8,
    /// Fixed biome, or `None` to derive one per column from climate noise.
    pub biome: Option<Biome>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaveConfig {
    /// Approximate percentage of underground tiles carved by cellular automata.
    pub density: u8,
    /// Winding tunnels per 100 columns.
    pub tunnels: u8,
    /// Large rooms per 100 columns.
    pub chambers: u8,
    /// Tiles of untouched ground below the surface.
    pub min_depth: u16,
    /// Depth below which nothing is carved.
    pub max_depth: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OreRule {
    pub tile: TileId,
    /// Relative frequency among the rules valid at a location.
    pub weight: u32,
    pub depth: (u16, u16),
    pub vein: (u8, u8),
    /// Minimum distance between the starts of two veins of this ore.
    pub spacing: u8,
    /// Empty means every biome.
    #[serde(default)]
    pub biomes: Vec<Biome>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiquidConfig {
    /// Sea surface as a percentage of the height. Open space below it at the
    /// surface is filled.
    pub sea_level: Option<u8>,
    /// Ponds per 100 columns.
    pub ponds: u8,
    /// Rivers per 100 columns. Off in all presets.
    #[serde(default)]
    pub rivers: u8,
    /// Lava fills the lowest cave rows, as a percentage of the height.
    pub lava_depth: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VegetationConfig {
    /// Percentage of the biome's own density.
    pub trees: u16,
    pub plants: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpawnConfig {
    /// Protects a square of this radius. Zero disables protection.
    pub protection: u8,
    /// Standing positions that must be reachable on foot from the spawn.
    pub min_reachable: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenerationConfig {
    pub dimensions: Dimensions,
    pub palette: Palette,
    pub terrain: TerrainConfig,
    pub caves: Option<CaveConfig>,
    pub ores: Vec<OreRule>,
    /// Upper bound for ore, in tiles per thousand rock tiles.
    pub ore_density: u16,
    pub liquids: Option<LiquidConfig>,
    pub vegetation: Option<VegetationConfig>,
    pub structures: Vec<StructureRule>,
    pub spawn: SpawnConfig,
    /// Extra features. Empty in all presets.
    #[serde(default, skip_serializing_if = "FeatureConfig::is_empty")]
    pub features: FeatureConfig,
}

impl GenerationConfig {
    /// Complete configuration with all features the preset defines.
    pub fn preset(preset: TerrainPreset, dimensions: Dimensions) -> Self {
        use TerrainPreset as P;
        use TerrainStyle as S;
        let (style, ground, relief, hill_width, biome) = match preset {
            P::Empty => (S::Empty, 60, 0, 32, Some(Biome::Grassland)),
            P::Flat => (S::Surface, 50, 0, 32, Some(Biome::Grassland)),
            P::Grassland => (S::Surface, 42, 7, 36, Some(Biome::Grassland)),
            P::Forest => (S::Surface, 42, 9, 30, Some(Biome::Forest)),
            P::Jungle => (S::Surface, 45, 14, 22, Some(Biome::Jungle)),
            P::Desert => (S::Surface, 45, 8, 44, Some(Biome::Desert)),
            P::Snow => (S::Surface, 40, 12, 32, Some(Biome::Snow)),
            P::Ocean => (S::Surface, 72, 8, 40, Some(Biome::Ocean)),
            P::Islands => (S::Islands, 48, 14, 34, Some(Biome::Jungle)),
            P::FloatingIslands => (S::Floating, 45, 25, 22, Some(Biome::Grassland)),
            P::Mountains => (S::Surface, 42, 32, 34, Some(Biome::Snow)),
            P::Underground => (S::Underground, 50, 0, 32, Some(Biome::Grassland)),
            P::Volcanic => (S::Surface, 40, 20, 26, Some(Biome::Volcanic)),
            P::Swamp => (S::Surface, 50, 4, 16, Some(Biome::Swamp)),
            P::Canyon => (S::Canyon, 30, 45, 30, Some(Biome::Desert)),
            P::Varied => (S::Surface, 42, 14, 34, None),
        };
        let solid_ground = !matches!(style, S::Empty | S::Floating);
        let sea_level = match preset {
            P::Ocean => Some(40),
            P::Islands => Some(50),
            P::Swamp => Some(50),
            _ => None,
        };
        let ore = |tile, weight, depth, vein, spacing| OreRule {
            tile: TileId(tile),
            weight,
            depth,
            vein,
            spacing,
            biomes: Vec::new(),
        };
        Self {
            dimensions,
            palette: Palette::development(),
            terrain: TerrainConfig {
                style,
                ground,
                relief,
                hill_width,
                soil_depth: (3, 6),
                bedrock_rows: if solid_ground { 2 } else { 0 },
                biome,
            },
            caves: (solid_ground && preset != P::Flat).then_some(CaveConfig {
                density: if preset == P::Underground { 34 } else { 30 },
                tunnels: 4,
                chambers: 2,
                min_depth: 5,
                max_depth: None,
            }),
            ores: if style == S::Empty {
                Vec::new()
            } else {
                vec![
                    ore(1020, 60, (4, 400), (3, 8), 6),
                    ore(1021, 30, (10, 400), (3, 6), 9),
                    OreRule {
                        biomes: vec![Biome::Volcanic, Biome::Desert],
                        ..ore(1022, 25, (6, 400), (2, 5), 9)
                    },
                    ore(1023, 8, (22, 400), (1, 4), 14),
                ]
            },
            ore_density: 45,
            liquids: solid_ground.then_some(LiquidConfig {
                sea_level,
                ponds: if matches!(preset, P::Grassland | P::Forest | P::Jungle | P::Varied) {
                    2
                } else {
                    0
                },
                rivers: 0,
                lava_depth: match preset {
                    P::Flat => 0,
                    P::Volcanic => 25,
                    _ => 8,
                },
            }),
            vegetation: (style != S::Empty).then_some(VegetationConfig {
                trees: 100,
                plants: 100,
            }),
            structures: Vec::new(),
            spawn: SpawnConfig {
                protection: 2,
                min_reachable: 12,
            },
            features: FeatureConfig::default(),
        }
    }

    pub fn validate(&self) -> ComfortResult<()> {
        let (d, t) = (self.dimensions, &self.terrain);
        let c = self.caves.as_ref();
        let checks = [
            (
                "dimensions",
                d.width() >= 24 && d.height() >= 24 && d.area() <= 1_000_000,
            ),
            ("terrain.ground", (10..=90).contains(&t.ground)),
            ("terrain.relief", t.relief <= 60),
            ("terrain.hill_width", (4..=1024).contains(&t.hill_width)),
            ("terrain.soil_depth", t.soil_depth.0 <= t.soil_depth.1),
            (
                "terrain.bedrock_rows",
                u16::from(t.bedrock_rows) <= d.height() / 8,
            ),
            (
                "caves",
                c.is_none_or(|c| c.density <= 60 && c.tunnels <= 50 && c.chambers <= 50),
            ),
            ("ore_density", self.ore_density <= 300),
            (
                "ores",
                self.ores.len() <= 64
                    && self.ores.iter().all(|o| {
                        !o.tile.is_air()
                            && o.depth.0 <= o.depth.1
                            && 0 < o.vein.0
                            && o.vein.0 <= o.vein.1
                    }),
            ),
            (
                "liquids",
                self.liquids.as_ref().is_none_or(|l| {
                    l.sea_level.is_none_or(|s| (5..=95).contains(&s))
                        && l.ponds <= 20
                        && l.rivers <= 10
                        && l.lava_depth <= 50
                }),
            ),
            (
                "vegetation",
                self.vegetation
                    .as_ref()
                    .is_none_or(|v| v.trees <= 400 && v.plants <= 400),
            ),
            ("structures", self.structures.len() <= 64),
            ("spawn.protection", self.spawn.protection <= 8),
        ];
        match checks.iter().find(|(_, ok)| !ok) {
            Some((name, _)) => Err(ComfortError::config(format!(
                "generation setting '{name}' is invalid"
            ))),
            None => {
                self.features.validate()?;
                self.structures.iter().try_for_each(StructureRule::validate)
            }
        }
    }
}
