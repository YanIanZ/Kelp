use super::Palette;
use crate::base::TileId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Biome {
    Grassland,
    Forest,
    Jungle,
    Desert,
    Snow,
    Ocean,
    Swamp,
    Volcanic,
}

impl Biome {
    /// Picks from temperature and moisture, each -1..=1.
    pub fn from_climate(temperature: f32, moisture: f32) -> Self {
        match (temperature, moisture) {
            (t, _) if t < -0.35 => Self::Snow,
            (t, m) if t > 0.3 && m < -0.05 => Self::Desert,
            (t, m) if t > 0.2 && m > 0.2 => Self::Jungle,
            (_, m) if m > 0.4 => Self::Swamp,
            (_, m) if m > 0.05 => Self::Forest,
            _ => Self::Grassland,
        }
    }
    /// Top block and the block below it.
    pub fn ground(self, p: &Palette) -> (TileId, TileId) {
        match self {
            Self::Grassland | Self::Forest | Self::Jungle => (p.grass, p.soil),
            Self::Desert | Self::Ocean => (p.sand, p.sand),
            Self::Snow => (p.snow, p.soil),
            Self::Swamp => (p.mud, p.mud),
            Self::Volcanic => (p.ash, p.ash),
        }
    }
    /// Percentage of columns with a (tree, small plant), before density settings.
    pub fn plants(self) -> (u32, u32) {
        match self {
            Self::Grassland => (4, 25),
            Self::Forest => (16, 25),
            Self::Jungle => (22, 45),
            Self::Desert => (6, 3),
            Self::Snow => (7, 4),
            Self::Swamp => (9, 30),
            Self::Ocean | Self::Volcanic => (0, 0),
        }
    }
}
