use super::Area;
use crate::base::{AccountId, ContainerId, ItemId, TileId};
pub use comfort::prelude::TileFlags;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Flags beyond those Comfort defines. Bits 0 to 3 belong to Comfort.
pub mod flags {
    use super::TileFlags;
    /// Harms players who touch it.
    pub const HAZARD: TileFlags = TileFlags(1 << 4);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Liquid {
    #[default]
    None,
    /// Level 1 to 15.
    Water(u8),
    Lava(u8),
}

/// Eight bytes, no heap data. Rare attributes live in [`TileDetail`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Tile {
    pub fg: TileId,
    pub bg: TileId,
    pub flags: TileFlags,
    /// Hits received so far.
    pub damage: u8,
    pub(super) liquid: u8,
}

impl Tile {
    pub const AIR: Self = Self {
        fg: TileId::AIR,
        bg: TileId::AIR,
        flags: TileFlags::NONE,
        damage: 0,
        liquid: 0,
    };
    pub const fn solid(fg: TileId) -> Self {
        Self {
            fg,
            flags: TileFlags::SOLID,
            ..Self::AIR
        }
    }
    pub const fn decor(fg: TileId) -> Self {
        Self { fg, ..Self::AIR }
    }
    pub const fn with_bg(mut self, bg: TileId) -> Self {
        self.bg = bg;
        self
    }
    pub const fn with_flag(mut self, flag: TileFlags) -> Self {
        self.flags.0 |= flag.0;
        self
    }
    pub const fn without_flag(mut self, flag: TileFlags) -> Self {
        self.flags.0 &= !flag.0;
        self
    }
    pub const fn with_damage(mut self, hits: u8) -> Self {
        self.damage = hits;
        self
    }
    pub fn with_liquid(mut self, liquid: Liquid) -> Self {
        self.liquid = match liquid {
            Liquid::Water(n) if n > 0 => 0x10 | n.min(15),
            Liquid::Lava(n) if n > 0 => 0x20 | n.min(15),
            _ => 0,
        };
        self
    }
    pub const fn liquid(self) -> Liquid {
        match (self.liquid >> 4, self.liquid & 15) {
            (1, n) => Liquid::Water(n),
            (2, n) => Liquid::Lava(n),
            _ => Liquid::None,
        }
    }
    pub const fn has(self, flag: TileFlags) -> bool {
        self.flags.contains(flag)
    }
    pub const fn is_solid(self) -> bool {
        self.has(TileFlags::SOLID)
    }
    /// Nothing in the foreground. There may still be a background or liquid.
    pub const fn is_open(self) -> bool {
        self.fg.is_air()
    }
    pub const fn is_hazard(self) -> bool {
        self.has(flags::HAZARD) || matches!(self.liquid(), Liquid::Lava(_))
    }
    pub(crate) const fn raw_liquid(self) -> u8 {
        self.liquid
    }
    /// `None` for a value that [`Self::with_liquid`] never produces.
    pub(crate) const fn with_raw_liquid(mut self, raw: u8) -> Option<Self> {
        if raw != 0 && (raw & 15 == 0 || !matches!(raw >> 4, 1 | 2)) {
            return None;
        }
        self.liquid = raw;
        Some(self)
    }
    pub(super) fn to_bytes(self) -> [u8; 8] {
        let mut b = [0; 8];
        b[..2].copy_from_slice(&self.fg.0.to_le_bytes());
        b[2..4].copy_from_slice(&self.bg.0.to_le_bytes());
        b[4..6].copy_from_slice(&self.flags.0.to_le_bytes());
        b[6] = self.damage;
        b[7] = self.liquid;
        b
    }
    pub(super) fn from_bytes(b: [u8; 8]) -> Self {
        Self {
            fg: TileId(u16::from_le_bytes([b[0], b[1]])),
            bg: TileId(u16::from_le_bytes([b[2], b[3]])),
            flags: TileFlags(u16::from_le_bytes([b[4], b[5]])),
            damage: b[6],
            liquid: b[7],
        }
    }
}

/// Sparse per-tile data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TileDetail {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<AccountId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<ContainerId>,
    /// Seed and planting time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planted: Option<(ItemId, u64)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub data: BTreeMap<String, String>,
    /// Of a lock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<Box<Area>>,
}
