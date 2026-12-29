//! Terrain images for inspection. Writes PNG with stored (uncompressed) deflate
//! blocks, which needs no image library and is adequate for tiny previews.
use super::{Liquid, Tile, World};
use crate::base::{ComfortError, ComfortResult, TileId};

/// Color for a block. `None` falls back to a hash of its number.
pub type Colors<'a> = &'a dyn Fn(TileId) -> Option<[u8; 3]>;

fn color(tile: Tile, colors: Colors) -> [u8; 3] {
    match tile.liquid() {
        Liquid::Water(_) => return [52, 120, 200],
        Liquid::Lava(_) => return [232, 92, 28],
        Liquid::None => {}
    }
    let lookup = |id: TileId| {
        colors(id).unwrap_or_else(|| {
            let h = crate::base::num::fnv1a(&id.0.to_le_bytes()).to_le_bytes();
            [h[0] / 2 + 64, h[1] / 2 + 64, h[2] / 2 + 64]
        })
    };
    if !tile.fg.is_air() {
        lookup(tile.fg)
    } else if !tile.bg.is_air() {
        lookup(tile.bg).map(|c| c / 3)
    } else {
        [168, 212, 240]
    }
}

/// Pixels before encoding, one color per tile.
struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 3]>,
}

const SPAWN: [u8; 3] = [255, 0, 200];

impl Canvas {
    fn new(width: usize, height: usize, fill: [u8; 3]) -> Self {
        Self {
            width,
            height,
            pixels: vec![fill; width * height],
        }
    }
    fn of(world: &World, colors: Colors) -> Self {
        let d = world.dimensions();
        let tiles = world.grid().tiles().iter();
        let mut canvas = Self {
            width: d.width().into(),
            height: d.height().into(),
            pixels: tiles.map(|t| color(*t, colors)).collect(),
        };
        let spawn = world.spawn();
        canvas.set(spawn.x as usize, spawn.y as usize, SPAWN);
        canvas
    }
    fn set(&mut self, x: usize, y: usize, c: [u8; 3]) {
        if x < self.width && y < self.height {
            self.pixels[y * self.width + x] = c;
        }
    }
    fn draw(&mut self, other: &Self, x: usize, y: usize) {
        for (row, line) in other.pixels.chunks(other.width).enumerate() {
            for (column, c) in line.iter().enumerate() {
                self.set(x + column, y + row, *c);
            }
        }
    }
}

/// Draws each tile as a square of `scale` pixels and marks the spawn in magenta.
pub fn png(world: &World, scale: u32, colors: Colors) -> ComfortResult<Vec<u8>> {
    encode(&Canvas::of(world, colors), scale)
}

/// Shows where two versions of a world differ. Unchanged tiles are dimmed, tiles
/// that became solid are green, tiles that opened are red, others are yellow.
pub fn difference(old: &World, new: &World, scale: u32, colors: Colors) -> ComfortResult<Vec<u8>> {
    let changes = old.grid().diff(new.grid())?;
    let mut canvas = Canvas::of(new, colors);
    for c in &mut canvas.pixels {
        *c = c.map(|v| v / 3);
    }
    for (p, before, after) in changes {
        let mark = match (before.is_solid(), after.is_solid()) {
            (false, true) => [70, 220, 90],
            (true, false) => [235, 70, 60],
            _ => [240, 210, 60],
        };
        canvas.set(p.x as usize, p.y as usize, mark);
    }
    encode(&canvas, scale)
}

/// Several worlds in rows of `columns`, for comparing seeds or presets.
pub fn sheet(
    worlds: &[World],
    columns: usize,
    scale: u32,
    colors: Colors,
) -> ComfortResult<Vec<u8>> {
    const GAP: usize = 2;
    let columns = columns.clamp(1, worlds.len().max(1));
    let size = |f: fn(crate::base::Dimensions) -> u16| {
        worlds
            .iter()
            .map(|w| usize::from(f(w.dimensions())))
            .max()
            .ok_or_else(|| ComfortError::validation("nothing to draw"))
    };
    let (w, h) = (
        size(crate::base::Dimensions::width)? + GAP,
        size(crate::base::Dimensions::height)? + GAP,
    );
    let rows = worlds.len().div_ceil(columns);
    // Before allocating, because sizes multiply quickly.
    if (w * columns).saturating_mul(h * rows) > MAX_PIXELS as usize {
        return Err(ComfortError::limit_exceeded("preview would be too large"));
    }
    let mut canvas = Canvas::new(w * columns + GAP, h * rows + GAP, [24, 24, 28]);
    for (i, world) in worlds.iter().enumerate() {
        let (x, y) = (i % columns * w + GAP, i / columns * h + GAP);
        canvas.draw(&Canvas::of(world, colors), x, y);
    }
    encode(&canvas, scale)
}

const MAX_PIXELS: u64 = 16_000_000;

fn encode(canvas: &Canvas, scale: u32) -> ComfortResult<Vec<u8>> {
    let side = |n: usize| crate::base::num::convert::<_, u32>(n).map(|n| n.saturating_mul(scale));
    let (w, h) = (side(canvas.width)?, side(canvas.height)?);
    if scale == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(ComfortError::limit_exceeded("preview would be too large"));
    }
    let mut raw = Vec::with_capacity((w as usize * 3 + 1) * h as usize);
    for pixels in canvas.pixels.chunks(canvas.width) {
        let mut line = vec![0];
        for c in pixels {
            (0..scale).for_each(|_| line.extend(c));
        }
        (0..scale).for_each(|_| raw.extend(&line));
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = [w.to_be_bytes(), h.to_be_bytes()].concat();
    header.extend([8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib(&raw));
    chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn zlib(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let blocks = raw.chunks(0xffff);
    let last = blocks.len().saturating_sub(1);
    for (i, block) in blocks.enumerate() {
        let n = block.len() as u16;
        out.push(u8::from(i == last));
        out.extend(n.to_le_bytes());
        out.extend((!n).to_le_bytes());
        out.extend(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    out.extend((b << 16 | a).to_be_bytes());
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(data);
    let mut crc = !0u32;
    for byte in &out[start..] {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                crc >> 1 ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    out.extend((!crc).to_be_bytes());
}
