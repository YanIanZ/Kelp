//! Binary world format: magic, JSON header, run-length encoded tiles, checksum.
//! A delta holds only dirty chunks and applies to the snapshot it was taken from.
use super::{world::Header, Tile, TileGrid, World};
use crate::base::{num::fnv1a, schema::Schema, ComfortError, ComfortResult, WorldId};

const HEADER: Schema = Schema {
    kind: "kelp-world",
    migrations: &[],
    max_bytes: 16 * 1024 * 1024,
};
const FULL: &[u8; 4] = b"KLW1";
const DELTA: &[u8; 4] = b"KLD1";
/// Upper bound on area accepted from storage.
const MAX_AREA: u32 = 1_000_000;

fn corrupt(why: &str) -> ComfortError {
    ComfortError::storage(format!("world snapshot: {why}"))
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> ComfortResult<&'a [u8]> {
        let (head, rest) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| corrupt("truncated"))?;
        self.0 = rest;
        Ok(head)
    }
    fn u32(&mut self) -> ComfortResult<u32> {
        Ok(self
            .take(4)?
            .iter()
            .rev()
            .fold(0, |v, b| v << 8 | u32::from(*b)))
    }
}

fn put_runs(out: &mut Vec<u8>, tiles: impl Iterator<Item = Tile>) {
    let mut run: Option<(Tile, u16)> = None;
    let mut flush = |run: Option<(Tile, u16)>| {
        if let Some((tile, n)) = run {
            out.extend(n.to_le_bytes());
            out.extend(tile.to_bytes());
        }
    };
    for tile in tiles {
        run = match run {
            Some((t, n)) if t == tile && n < u16::MAX => Some((t, n + 1)),
            other => {
                flush(other);
                Some((tile, 1))
            }
        };
    }
    flush(run);
}

fn get_runs(input: &mut Reader, count: usize) -> ComfortResult<Vec<Tile>> {
    let mut tiles = Vec::with_capacity(count);
    while tiles.len() < count {
        let run = input.take(10)?;
        let n = usize::from(u16::from_le_bytes([run[0], run[1]]));
        if n == 0 || n > count - tiles.len() {
            return Err(corrupt("invalid run"));
        }
        let mut bytes = [0; 8];
        bytes.copy_from_slice(&run[2..]);
        tiles.resize(tiles.len() + n, Tile::from_bytes(bytes));
    }
    Ok(tiles)
}

fn open<'a>(magic: &[u8; 4], bytes: &'a [u8]) -> ComfortResult<Reader<'a>> {
    let (body, sum) = bytes
        .split_at_checked(bytes.len().saturating_sub(8))
        .ok_or_else(|| corrupt("truncated"))?;
    if sum != fnv1a(body).to_le_bytes() {
        return Err(corrupt("checksum mismatch"));
    }
    let mut r = Reader(body);
    if r.take(4)? != magic {
        return Err(corrupt("unknown format"));
    }
    Ok(r)
}

impl World {
    fn start(&self, magic: &[u8; 4]) -> ComfortResult<Vec<u8>> {
        let header = HEADER.encode(&self.header())?;
        let mut out = magic.to_vec();
        out.extend((header.len() as u32).to_le_bytes());
        out.extend(header);
        Ok(out)
    }

    pub fn to_snapshot(&self) -> ComfortResult<Vec<u8>> {
        let mut out = self.start(FULL)?;
        put_runs(&mut out, self.grid.tiles().iter().copied());
        let sum = fnv1a(&out);
        out.extend(sum.to_le_bytes());
        Ok(out)
    }

    pub fn from_snapshot(bytes: &[u8]) -> ComfortResult<Self> {
        let mut r = open(FULL, bytes)?;
        let header = header(&mut r)?;
        let tiles = get_runs(&mut r, header.dimensions.area() as usize)?;
        if !r.0.is_empty() {
            return Err(corrupt("trailing data"));
        }
        let grid = TileGrid::from_tiles(header.dimensions, tiles);
        Self::from_header(header, grid)
    }

    /// Everything changed since [`Self::mark_saved`] on the base snapshot.
    pub fn to_delta(&self, base_revision: u64) -> ComfortResult<Vec<u8>> {
        let mut out = self.start(DELTA)?;
        out.extend(base_revision.to_le_bytes());
        out.extend((self.grid.dirty_chunks().count() as u32).to_le_bytes());
        for chunk in self.grid.dirty_chunks() {
            let rect = self
                .grid
                .chunk_rect(chunk)
                .ok_or_else(|| corrupt("chunk index"))?;
            out.extend((chunk as u32).to_le_bytes());
            put_runs(&mut out, self.grid.region(rect).map(|(_, t)| t));
        }
        let sum = fnv1a(&out);
        out.extend(sum.to_le_bytes());
        Ok(out)
    }

    /// Reconstructs the state a delta was taken from.
    pub fn with_delta(&self, bytes: &[u8]) -> ComfortResult<Self> {
        let mut r = open(DELTA, bytes)?;
        let header = header(&mut r)?;
        if header.id != self.id
            || header.dimensions != self.dimensions()
            || r.take(8)? != self.revision.to_le_bytes()
        {
            return Err(corrupt("delta belongs to another snapshot"));
        }
        let mut grid = self.grid.clone();
        for _ in 0..r.u32()? {
            let chunk = r.u32()? as usize;
            let rect = grid
                .chunk_rect(chunk)
                .ok_or_else(|| corrupt("chunk index"))?;
            let tiles = get_runs(&mut r, rect.area() as usize)?;
            for (p, t) in rect.iter().zip(tiles) {
                grid.set(p, t)?;
            }
        }
        if !r.0.is_empty() {
            return Err(corrupt("trailing data"));
        }
        Self::from_header(header, grid)
    }

    /// Call after a full snapshot was stored durably.
    pub fn mark_saved(&mut self) {
        self.grid.clear_dirty();
    }
    /// Takes [`Self::mark_saved`] back after all, for a snapshot that failed.
    pub fn mark_unsaved(&mut self) {
        self.grid.set_dirty();
    }

    /// Independent copy under a new name, without owner or regions.
    pub fn duplicate(&self, id: WorldId) -> Self {
        let mut copy = Self::from_grid(id, self.grid.clone(), self.spawn(), self.origin);
        // Containers and planted seeds would otherwise exist twice.
        copy.details = self
            .details
            .iter()
            .filter(|(_, d)| d.label.is_some())
            .map(|(p, d)| {
                (
                    *p,
                    super::TileDetail {
                        label: d.label.clone(),
                        ..Default::default()
                    },
                )
            })
            .collect();
        copy
    }
    /// Fingerprint of the terrain.
    pub fn terrain_hash(&self) -> u64 {
        self.grid.tiles().iter().fold(0, |h, t| {
            (h ^ u64::from_le_bytes(t.to_bytes()))
                .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                .rotate_left(23)
        })
    }
}

fn header(r: &mut Reader) -> ComfortResult<Header> {
    let n = r.u32()? as usize;
    let header: Header = HEADER.decode(r.take(n)?)?;
    if header.dimensions.area() > MAX_AREA {
        return Err(corrupt("world too large"));
    }
    Ok(header)
}
