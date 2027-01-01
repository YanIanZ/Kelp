//! Files of Kelp in Comfort's Compact Format. Comfort owns the container with its
//! directory, checksums and compression. Which sections there are and what they mean is
//! decided here.
//!
//! These files carry copies. What counts is always in the database.
mod world;

pub use world::{encode_world, WorldFile};

use crate::base::ComfortResult;
use comfort::storage::ccf::{Compression, Format, Options, Registry};

/// Worlds, see [`WorldFile`].
pub const KWRLD: Format = Format {
    extension: "kwrld",
    id: u32::from_le_bytes(*b"KWRL"),
    schema: 1,
};

/// Limits for files from anywhere. The largest world is far below them.
pub const LIMITS: Options = Options {
    compression: Compression::Auto,
    minimum: 512,
    savings: 10,
    max_decoded: 32 << 20,
    ratio: 256,
};

/// Every format this build reads and writes.
pub fn registry() -> ComfortResult<Registry> {
    let mut all = Registry::default();
    all.register(KWRLD)?;
    Ok(all)
}
