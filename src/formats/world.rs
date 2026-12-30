//! `.kwrld`: one world, in chunks that can be read one at a time.
//!
//! | Section | Content | Required |
//! |---|---|---|
//! | 1 | Name, size, spawn, category, revision, origin | Yes |
//! | 2 | Edge and number of chunks, number of stored ones, fingerprint of the terrain | Yes |
//! | 3 | Settings | Yes |
//! | 4 | Owner, rights and regions | Yes |
//! | 5 | Details of single tiles | Yes |
//! | 6 | Audit log | No |
//! | 256 and up | One chunk each, left out if it is only air | |
//!
//! A chunk holds four layers: foreground, background, flags, and damage with liquid. Each
//! has its length in four bytes and Comfort's integer encoding.
use super::KWRLD;
use crate::base::{
    schema::Schema, ComfortError, ComfortResult, Dimensions, Seed, TileId, TilePos, TileRect,
    WorldId,
};
use crate::permissions::AccessList;
use crate::worlds::{
    Header, PolicyRecord, Tile, TileDetail, TileFlags, TileGrid, World, WorldCategory, WorldRegion,
    WorldSettings,
};
use comfort::storage::ccf::{grid, Document, Entry, Format, Options, Reader, Writer};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Seek, Write};

const HEAD: u32 = 1;
const TERRAIN: u32 = 2;
const SETTINGS: u32 = 3;
const ACCESS: u32 = 4;
const DETAILS: u32 = 5;
const AUDIT: u32 = 6;
const CHUNKS: u32 = 256;

/// Codecs of sections.
const JSON: u16 = 1;
const LAYERS: u16 = 2;

/// Edge of a chunk in files. Larger than [`crate::worlds::CHUNK`], see
/// `docs/rewrite/KWRLD.md` for the measurements.
const EDGE: u32 = 32;
const EDGES: [u32; 4] = [8, 16, 32, 64];
const MAX_AREA: u32 = 1_000_000;
/// Comfort allows 4096 sections.
const MAX_CHUNKS: u32 = 4096 - 16;

const fn json(kind: &'static str) -> Schema {
    Schema {
        kind,
        migrations: &[],
        max_bytes: 16 << 20,
    }
}
const HEAD_JSON: Schema = json("kwrld-head");
const TERRAIN_JSON: Schema = json("kwrld-terrain");
const SETTINGS_JSON: Schema = json("kwrld-settings");
const ACCESS_JSON: Schema = json("kwrld-access");
const DETAILS_JSON: Schema = json("kwrld-details");
const AUDIT_JSON: Schema = json("kwrld-audit");

fn corrupt(why: &str) -> ComfortError {
    ComfortError::validation(format!("world file: {why}"))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    id: WorldId,
    dimensions: Dimensions,
    spawn: TilePos,
    category: WorldCategory,
    revision: u64,
    origin: Option<(Seed, u32)>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Terrain {
    edge: u32,
    chunks: u32,
    /// Without it a chunk that was lost would look like air.
    stored: u32,
    fingerprint: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rights {
    access: AccessList,
    regions: BTreeMap<crate::base::DefId, WorldRegion>,
}

/// How a world is cut into chunks, row by row.
#[derive(Clone, Copy)]
struct Cut {
    dimensions: Dimensions,
    edge: u32,
}
impl Cut {
    fn columns(self) -> u32 {
        u32::from(self.dimensions.width()).div_ceil(self.edge)
    }
    fn count(self) -> u32 {
        self.columns() * u32::from(self.dimensions.height()).div_ceil(self.edge)
    }
    fn rect(self, chunk: u32) -> TileRect {
        let (x, y) = (chunk % self.columns(), chunk / self.columns());
        let corner = TilePos::new((x * self.edge) as i32, (y * self.edge) as i32);
        TileRect::new(corner, self.edge, self.edge).intersection(&self.dimensions.rect())
    }
}

fn pack(tiles: &[Tile]) -> ComfortResult<Vec<u8>> {
    let layers: [fn(&Tile) -> u32; 4] = [
        |t| t.fg.0.into(),
        |t| t.bg.0.into(),
        |t| t.flags.0.into(),
        |t| u32::from(t.damage) | u32::from(t.raw_liquid()) << 8,
    ];
    let mut out = Vec::new();
    for layer in layers {
        let values: Vec<u32> = tiles.iter().map(layer).collect();
        let bytes = grid::encode(&values)?;
        out.extend((bytes.len() as u32).to_le_bytes());
        out.extend(bytes);
    }
    Ok(out)
}

fn unpack(mut data: &[u8], count: usize) -> ComfortResult<Vec<Tile>> {
    let mut layer = || -> ComfortResult<Vec<u32>> {
        let (size, rest) = data.split_first_chunk().ok_or_else(|| corrupt("layer"))?;
        let size = u32::from_le_bytes(*size) as usize;
        let (bytes, rest) = rest
            .split_at_checked(size)
            .ok_or_else(|| corrupt("layer"))?;
        data = rest;
        grid::decode(bytes, count)
    };
    let (fg, bg, flags, rest) = (layer()?, layer()?, layer()?, layer()?);
    if !data.is_empty() {
        return Err(corrupt("trailing data in a chunk"));
    }
    let short = |v: u32| u16::try_from(v).map_err(|_| corrupt("value out of range"));
    (0..count)
        .map(|i| {
            let [damage, liquid] = short(rest[i])?.to_le_bytes();
            let mut tile = Tile::AIR.with_damage(damage);
            tile.fg = TileId(short(fg[i])?);
            tile.bg = TileId(short(bg[i])?);
            tile.flags = TileFlags(short(flags[i])?);
            tile.with_raw_liquid(liquid)
                .ok_or_else(|| corrupt("unknown liquid"))
        })
        .collect()
}

fn write<W: Write + Seek>(
    world: &World,
    output: W,
    options: Options,
    edge: u32,
) -> ComfortResult<W> {
    let parts = world.header();
    let cut = Cut {
        dimensions: world.dimensions(),
        edge,
    };
    if cut.count() > MAX_CHUNKS {
        return Err(ComfortError::limit_exceeded("world has too many chunks"));
    }
    let mut chunks = Vec::new();
    for chunk in 0..cut.count() {
        let tiles: Vec<Tile> = world
            .grid()
            .region(cut.rect(chunk))
            .map(|(_, t)| t)
            .collect();
        if tiles.iter().any(|t| *t != Tile::AIR) {
            chunks.push((CHUNKS + chunk, pack(&tiles)?));
        }
    }
    let head = Head {
        id: parts.id,
        dimensions: cut.dimensions,
        spawn: parts.spawn,
        category: parts.category,
        revision: parts.revision,
        origin: parts.origin,
    };
    let terrain = Terrain {
        edge,
        chunks: cut.count(),
        stored: chunks.len() as u32,
        fingerprint: world.terrain_hash(),
    };
    let rights = Rights {
        access: parts.access,
        regions: parts.regions,
    };
    let mut out = Writer::new(output, KWRLD, 6 + chunks.len(), options)?;
    for (id, optional, bytes) in [
        (HEAD, false, HEAD_JSON.encode(&head)?),
        (TERRAIN, false, TERRAIN_JSON.encode(&terrain)?),
        (SETTINGS, false, SETTINGS_JSON.encode(&parts.settings)?),
        (ACCESS, false, ACCESS_JSON.encode(&rights)?),
        (DETAILS, false, DETAILS_JSON.encode(&parts.details)?),
        (AUDIT, true, AUDIT_JSON.encode(&parts.audit)?),
    ] {
        out.section(id, JSON, optional, false, &bytes)?;
    }
    for (id, bytes) in chunks {
        out.section(id, LAYERS, false, false, &bytes)?;
    }
    out.finish()
}

/// The file as bytes. `edge` is 8, 16, 32 or 64, and `None` takes the usual one.
pub fn encode_world(world: &World, edge: Option<u32>, options: Options) -> ComfortResult<Vec<u8>> {
    let edge = edge.unwrap_or(EDGE);
    if !EDGES.contains(&edge) {
        return Err(ComfortError::validation("unsupported size of chunks"));
    }
    Ok(write(world, std::io::Cursor::new(Vec::new()), options, edge)?.into_inner())
}

impl Document for World {
    const FORMAT: Format = KWRLD;
    fn encode<W: Write + Seek>(&self, output: W, options: Options) -> ComfortResult<()> {
        write(self, output, options, EDGE).map(drop)
    }
    fn decode<R: Read + Seek>(input: Reader<R>) -> ComfortResult<Self> {
        WorldFile::from_reader(input)?.load()
    }
}

/// An open file. Only what is asked for is read and unpacked.
pub struct WorldFile<R> {
    reader: Reader<R>,
    head: Head,
    terrain: Terrain,
}
impl<R: Read + Seek> WorldFile<R> {
    pub fn open(input: R) -> ComfortResult<Self> {
        Self::from_reader(Reader::open(input, KWRLD, super::LIMITS)?)
    }
    fn from_reader(mut reader: Reader<R>) -> ComfortResult<Self> {
        reader.validate_schema(|e| known(e).is_some())?;
        if reader
            .entries()
            .any(|e| known(e).is_some_and(|codec| codec != e.codec))
        {
            return Err(corrupt("unknown codec"));
        }
        let head: Head = HEAD_JSON.decode(&reader.section(HEAD)?)?;
        let terrain: Terrain = TERRAIN_JSON.decode(&reader.section(TERRAIN)?)?;
        if head.dimensions.area() > MAX_AREA || !EDGES.contains(&terrain.edge) {
            return Err(corrupt("unsupported size"));
        }
        let file = Self {
            reader,
            head,
            terrain,
        };
        let count = file.cut().count();
        let ids = || {
            file.reader
                .entries()
                .filter(|e| e.id >= CHUNKS)
                .map(|e| e.id)
        };
        if count > MAX_CHUNKS
            || terrain.chunks != count
            || ids().count() != terrain.stored as usize
            || ids().any(|id| id - CHUNKS >= count)
        {
            return Err(corrupt("chunks do not match the size"));
        }
        Ok(file)
    }
    fn cut(&self) -> Cut {
        Cut {
            dimensions: self.head.dimensions,
            edge: self.terrain.edge,
        }
    }
    pub fn id(&self) -> &WorldId {
        &self.head.id
    }
    pub fn dimensions(&self) -> Dimensions {
        self.head.dimensions
    }
    pub fn revision(&self) -> u64 {
        self.head.revision
    }
    pub fn chunks(&self) -> u32 {
        self.terrain.chunks
    }
    /// Area and tiles of one chunk, row by row.
    pub fn chunk(&mut self, chunk: u32) -> ComfortResult<(TileRect, Vec<Tile>)> {
        if chunk >= self.terrain.chunks {
            return Err(ComfortError::not_found("chunk"));
        }
        let rect = self.cut().rect(chunk);
        let (id, count) = (CHUNKS + chunk, rect.area() as usize);
        if !self.reader.entries().any(|e| e.id == id) {
            return Ok((rect, vec![Tile::AIR; count]));
        }
        Ok((rect, unpack(&self.reader.section(id)?, count)?))
    }
    /// The whole world, after comparing its terrain with the fingerprint.
    pub fn load(mut self) -> ComfortResult<World> {
        let mut grid = TileGrid::new(self.head.dimensions);
        for chunk in 0..self.terrain.chunks {
            let (rect, tiles) = self.chunk(chunk)?;
            for (p, tile) in rect.iter().zip(tiles) {
                grid.set(p, tile)?;
            }
        }
        grid.clear_dirty();
        let settings: WorldSettings = SETTINGS_JSON.decode(&self.reader.section(SETTINGS)?)?;
        let rights: Rights = ACCESS_JSON.decode(&self.reader.section(ACCESS)?)?;
        let details: Vec<(TilePos, TileDetail)> =
            DETAILS_JSON.decode(&self.reader.section(DETAILS)?)?;
        if !details.is_sorted_by(|a, b| a.0 < b.0) {
            return Err(corrupt("details out of order"));
        }
        let has_audit = self.reader.entries().any(|e| e.id == AUDIT);
        let audit: Vec<PolicyRecord> = match has_audit {
            true => AUDIT_JSON.decode(&self.reader.section(AUDIT)?)?,
            false => Vec::new(),
        };
        let world = World::from_header(
            Header {
                id: self.head.id,
                dimensions: self.head.dimensions,
                category: self.head.category,
                settings,
                access: rights.access,
                regions: rights.regions,
                spawn: self.head.spawn,
                origin: self.head.origin,
                revision: self.head.revision,
                details,
                audit,
                // What lies around has an owner's value and would exist twice.
                ground: None,
            },
            grid,
        )?;
        if world.terrain_hash() != self.terrain.fingerprint {
            return Err(corrupt("terrain differs from its fingerprint"));
        }
        Ok(world)
    }
}

/// Codec of a section this build knows.
fn known(entry: &Entry) -> Option<u16> {
    match entry.id {
        HEAD..=AUDIT => Some(JSON),
        CHUNKS.. => Some(LAYERS),
        _ => None,
    }
}
