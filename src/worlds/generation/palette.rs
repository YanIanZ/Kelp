use crate::base::TileId;
use serde::{Deserialize, Serialize};

/// Blocks used for generic terrain. Generators never name item numbers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub bedrock: TileId,
    pub rock: TileId,
    pub soil: TileId,
    pub grass: TileId,
    pub sand: TileId,
    pub snow: TileId,
    pub mud: TileId,
    pub ash: TileId,
    pub trunk: TileId,
    pub leaves: TileId,
    pub shrub: TileId,
    pub flowers: Vec<TileId>,
    pub cactus: TileId,
    pub boulder: TileId,
    pub cave_wall: TileId,
    pub exit: TileId,
}

impl Palette {
    /// Matches [`crate::testing::items`]. Soil, rock, bedrock, cave wall and
    /// exit use the numbers of the existing native terrain.
    pub fn development() -> Self {
        Self {
            bedrock: TileId(8),
            rock: TileId(10),
            soil: TileId(2),
            exit: TileId(6),
            cave_wall: TileId(14),
            grass: TileId(1001),
            sand: TileId(1002),
            snow: TileId(1003),
            mud: TileId(1004),
            ash: TileId(1005),
            trunk: TileId(1010),
            leaves: TileId(1011),
            shrub: TileId(1012),
            flowers: vec![TileId(1013), TileId(1014)],
            cactus: TileId(1015),
            boulder: TileId(1016),
        }
    }
}
