use super::{Tile, TileGrid};
use crate::base::{schema::Schema, ComfortError, ComfortResult, Dimensions, TilePos, TileRect};
use serde::{Deserialize, Serialize};

const SCHEMA: Schema = Schema {
    kind: "kelp-stamp",
    migrations: &[],
    max_bytes: 4 * 1024 * 1024,
};

/// Stored form. Each run is a length and an index into the palette.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    dimensions: Dimensions,
    palette: Vec<Option<[u8; 8]>>,
    runs: Vec<(u32, u32)>,
}

/// Rectangular pattern. `None` leaves the target unchanged. Used as clipboard,
/// brush and structure template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    dimensions: Dimensions,
    tiles: Vec<Option<Tile>>,
}

impl Stamp {
    /// Builds from rows of characters. A space leaves the target unchanged.
    pub fn from_rows(rows: &[&str], legend: impl Fn(char) -> Option<Tile>) -> ComfortResult<Self> {
        let width = rows.first().map_or(0, |r| r.chars().count());
        let (w, h) = (
            crate::base::num::convert(width)?,
            crate::base::num::convert(rows.len())?,
        );
        let mut tiles = Vec::new();
        for row in rows {
            if row.chars().count() != width {
                return Err(ComfortError::validation("stamp rows differ in length"));
            }
            for c in row.chars() {
                tiles.push(if c == ' ' {
                    None
                } else {
                    Some(
                        legend(c).ok_or_else(|| {
                            ComfortError::validation(format!("no legend for '{c}'"))
                        })?,
                    )
                });
            }
        }
        Ok(Self {
            dimensions: Dimensions::new(w, h)?,
            tiles,
        })
    }
    /// Copies an area that lies completely inside the grid.
    pub fn copy(grid: &TileGrid, rect: TileRect) -> ComfortResult<Self> {
        if rect.intersection(&grid.dimensions().rect()) != rect {
            return Err(ComfortError::validation("area outside the world"));
        }
        Ok(Self {
            dimensions: Dimensions::new(rect.width as u16, rect.height as u16)?,
            tiles: grid.region(rect).map(|(_, t)| Some(t)).collect(),
        })
    }
    pub fn dimensions(&self) -> Dimensions {
        self.dimensions
    }
    /// File format for sharing patterns. Labels, containers and other details of
    /// tiles are not part of a stamp.
    pub fn to_json(&self) -> ComfortResult<Vec<u8>> {
        let mut palette: Vec<Option<Tile>> = Vec::new();
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for tile in &self.tiles {
            let index = palette.iter().position(|t| t == tile).unwrap_or_else(|| {
                palette.push(*tile);
                palette.len() - 1
            }) as u32;
            match runs.last_mut() {
                Some((n, last)) if *last == index => *n += 1,
                _ => runs.push((1, index)),
            }
        }
        SCHEMA.encode(&Document {
            dimensions: self.dimensions,
            palette: palette.iter().map(|t| t.map(Tile::to_bytes)).collect(),
            runs,
        })
    }
    pub fn from_json(bytes: &[u8]) -> ComfortResult<Self> {
        let bad = || ComfortError::validation("stamp file is inconsistent");
        let doc: Document = SCHEMA.decode(bytes)?;
        let area = doc.dimensions.area() as usize;
        // Checked before allocating, because the file is not trusted.
        let total: u64 = doc.runs.iter().map(|(n, _)| u64::from(*n)).sum();
        if area > 1_000_000 || total != area as u64 {
            return Err(bad());
        }
        let mut tiles = Vec::with_capacity(area);
        for (n, index) in doc.runs {
            let tile = doc.palette.get(index as usize).ok_or_else(bad)?;
            tiles.resize(tiles.len() + n as usize, tile.map(Tile::from_bytes));
        }
        Ok(Self {
            dimensions: doc.dimensions,
            tiles,
        })
    }
    fn remap(&self, dimensions: Dimensions, from: impl Fn(usize, usize) -> (usize, usize)) -> Self {
        let width = usize::from(self.dimensions.width());
        let mut tiles = Vec::with_capacity(self.tiles.len());
        for y in 0..usize::from(dimensions.height()) {
            for x in 0..usize::from(dimensions.width()) {
                let (sx, sy) = from(x, y);
                tiles.push(self.tiles[sy * width + sx]);
            }
        }
        Self { dimensions, tiles }
    }
    pub fn mirrored(&self) -> Self {
        let w = usize::from(self.dimensions.width());
        self.remap(self.dimensions, |x, y| (w - 1 - x, y))
    }
    pub fn flipped(&self) -> Self {
        let h = usize::from(self.dimensions.height());
        self.remap(self.dimensions, |x, y| (x, h - 1 - y))
    }
    /// Quarter turn clockwise.
    pub fn rotated(&self) -> Self {
        let h = usize::from(self.dimensions.height());
        let turned =
            Dimensions::new(self.dimensions.height(), self.dimensions.width()).expect("nonzero");
        self.remap(turned, |x, y| (y, h - 1 - x))
    }
    /// Omits air, so that pasting does not erase the target.
    pub fn without_air(mut self) -> Self {
        for t in &mut self.tiles {
            t.take_if(|t| *t == Tile::AIR);
        }
        self
    }
    /// Target positions with the pattern's top left corner at `at`.
    pub fn place(&self, at: TilePos) -> impl Iterator<Item = (TilePos, Tile)> + '_ {
        TileRect::new(
            at,
            u32::from(self.dimensions.width()),
            u32::from(self.dimensions.height()),
        )
        .iter()
        .zip(&self.tiles)
        .filter_map(|(p, t)| Some((p, (*t)?)))
    }
}
