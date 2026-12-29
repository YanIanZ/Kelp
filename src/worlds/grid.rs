use super::Tile;
use crate::base::{ComfortError, ComfortResult, Dimensions, TilePos, TileRect};

/// Edge length of a persistence and replication chunk.
pub const CHUNK: u32 = 16;

/// Dense row-major storage with one dirty bit per chunk.
#[derive(Clone, Debug)]
pub struct TileGrid {
    dimensions: Dimensions,
    tiles: Vec<Tile>,
    dirty: Vec<bool>,
}

impl PartialEq for TileGrid {
    /// Compares contents only.
    fn eq(&self, other: &Self) -> bool {
        self.dimensions == other.dimensions && self.tiles == other.tiles
    }
}

impl TileGrid {
    pub fn new(dimensions: Dimensions) -> Self {
        Self::from_tiles(dimensions, vec![Tile::AIR; dimensions.area() as usize])
    }
    pub(super) fn from_tiles(dimensions: Dimensions, tiles: Vec<Tile>) -> Self {
        debug_assert_eq!(tiles.len(), dimensions.area() as usize);
        let chunks = u32::from(dimensions.width()).div_ceil(CHUNK)
            * u32::from(dimensions.height()).div_ceil(CHUNK);
        Self {
            dimensions,
            tiles,
            dirty: vec![false; chunks as usize],
        }
    }
    pub fn dimensions(&self) -> Dimensions {
        self.dimensions
    }
    fn index(&self, p: TilePos) -> Option<usize> {
        self.dimensions
            .contains(p)
            .then(|| p.y as usize * usize::from(self.dimensions.width()) + p.x as usize)
    }
    pub fn get(&self, p: TilePos) -> Option<Tile> {
        self.index(p).map(|i| self.tiles[i])
    }
    /// Outside the world counts as solid.
    pub fn is_solid(&self, p: TilePos) -> bool {
        self.get(p).is_none_or(Tile::is_solid)
    }
    /// Returns the previous tile. Writing an equal tile does not mark it dirty.
    pub fn set(&mut self, p: TilePos, tile: Tile) -> ComfortResult<Tile> {
        let i = self
            .index(p)
            .ok_or_else(|| ComfortError::validation("tile outside the world"))?;
        let old = std::mem::replace(&mut self.tiles[i], tile);
        if old != tile {
            let columns = usize::from(self.dimensions.width()).div_ceil(CHUNK as usize);
            self.dirty[p.y as usize / CHUNK as usize * columns + p.x as usize / CHUNK as usize] =
                true;
        }
        Ok(old)
    }
    pub fn tiles(&self) -> &[Tile] {
        &self.tiles
    }
    pub fn iter(&self) -> impl Iterator<Item = (TilePos, Tile)> + '_ {
        let width = usize::from(self.dimensions.width());
        self.tiles
            .iter()
            .enumerate()
            .map(move |(i, t)| (TilePos::new((i % width) as i32, (i / width) as i32), *t))
    }
    /// Tiles of `rect` that lie inside the world, row by row.
    pub fn region(&self, rect: TileRect) -> impl Iterator<Item = (TilePos, Tile)> + '_ {
        let r = rect.intersection(&self.dimensions.rect());
        let width = usize::from(self.dimensions.width());
        (0..r.height as i32).flat_map(move |dy| {
            let start = r.min.offset(0, dy);
            let from = start.y as usize * width + start.x as usize;
            self.tiles[from..from + r.width as usize]
                .iter()
                .enumerate()
                .map(move |(dx, t)| (start.offset(dx as i32, 0), *t))
        })
    }
    pub fn neighbors(&self, p: TilePos) -> impl Iterator<Item = (TilePos, Tile)> + '_ {
        p.neighbors()
            .into_iter()
            .filter_map(|n| Some((n, self.get(n)?)))
    }
    /// Connected tiles for which `accept` holds. Fails beyond `limit` tiles.
    pub fn flood(
        &self,
        start: TilePos,
        limit: usize,
        accept: impl Fn(Tile) -> bool,
    ) -> ComfortResult<Vec<TilePos>> {
        let mut seen = vec![false; self.tiles.len()];
        let mut found = Vec::new();
        let mut visit = |p: TilePos, found: &mut Vec<TilePos>| {
            if let Some(i) = self.index(p) {
                if !std::mem::replace(&mut seen[i], true) && accept(self.tiles[i]) {
                    found.push(p);
                }
            }
        };
        visit(start, &mut found);
        let mut next = 0;
        while next < found.len() {
            if found.len() > limit {
                return Err(ComfortError::limit_exceeded("region too large"));
            }
            let p = found[next];
            next += 1;
            p.neighbors().into_iter().for_each(|n| visit(n, &mut found));
        }
        Ok(found)
    }
    /// Positions where two grids of equal size differ, as `(position, old, new)`.
    pub fn diff(&self, newer: &Self) -> ComfortResult<Vec<(TilePos, Tile, Tile)>> {
        if self.dimensions != newer.dimensions {
            return Err(ComfortError::validation("world sizes differ"));
        }
        Ok(self
            .iter()
            .zip(&newer.tiles)
            .filter(|((_, a), b)| a != *b)
            .map(|((p, a), b)| (p, a, *b))
            .collect())
    }

    /// Area of a chunk, clipped to the world.
    pub(super) fn chunk_rect(&self, chunk: usize) -> Option<TileRect> {
        let columns = usize::from(self.dimensions.width()).div_ceil(CHUNK as usize);
        (chunk < self.dirty.len()).then(|| {
            let corner = TilePos::new(
                (chunk % columns) as i32 * CHUNK as i32,
                (chunk / columns) as i32 * CHUNK as i32,
            );
            TileRect::new(corner, CHUNK, CHUNK).intersection(&self.dimensions.rect())
        })
    }
    /// Chunks modified since [`Self::clear_dirty`].
    pub fn dirty_chunks(&self) -> impl Iterator<Item = usize> + '_ {
        self.dirty
            .iter()
            .enumerate()
            .filter(|(_, d)| **d)
            .map(|(i, _)| i)
    }
    /// Areas modified since [`Self::clear_dirty`].
    pub fn dirty_regions(&self) -> impl Iterator<Item = TileRect> + '_ {
        self.dirty_chunks().filter_map(|c| self.chunk_rect(c))
    }
    pub fn clear_dirty(&mut self) {
        self.dirty.fill(false);
    }
    pub(super) fn set_dirty(&mut self) {
        self.dirty.fill(true);
    }
}
