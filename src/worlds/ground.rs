//! Where items lie in a world. The items themselves are in a container of kind
//! [`World`](crate::inventory::ContainerKind::World), so totals always agree. Positions
//! change with a [`WorldEdit`], which is stored together with the items.
use super::{World, WorldEdit};
use crate::base::{ComfortError, ComfortResult, ContainerId, Dimensions};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Pixels in the edge of a tile. Clients place items by pixels.
pub const TILE: u32 = 32;

/// One stack on the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pile {
    /// In the container.
    pub slot: u32,
    /// Upper left corner in pixels.
    pub x: u32,
    pub y: u32,
    /// When it was dropped, in milliseconds of the clock.
    pub at: u64,
}

/// Slots are used again, so piles go by numbers that never repeat. A late request for a
/// pile that is gone can then not hit the next one in its slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ground {
    container: ContainerId,
    next: u64,
    piles: BTreeMap<u64, Pile>,
}

/// Resulting piles. `None` stands for one that is gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundEdit {
    pub container: ContainerId,
    pub piles: Vec<(u64, Option<Pile>)>,
}

impl Ground {
    pub fn container(&self) -> ContainerId {
        self.container
    }
    /// Number of the next new pile.
    pub fn next(&self) -> u64 {
        self.next
    }
    pub fn piles(&self) -> &BTreeMap<u64, Pile> {
        &self.piles
    }
    pub(super) fn validate(&self, d: Dimensions) -> ComfortResult<()> {
        let mut slots = BTreeSet::new();
        let fits = |p: &Pile| p.x / TILE < d.width().into() && p.y / TILE < d.height().into();
        let good = |(n, p): (&u64, &Pile)| *n < self.next && fits(p) && slots.insert(p.slot);
        match self.piles.iter().all(good) {
            true => Ok(()),
            false => Err(ComfortError::validation("invalid items on the ground")),
        }
    }
}

impl World {
    /// `None` until something was dropped for the first time.
    pub fn ground(&self) -> Option<&Ground> {
        self.ground.as_ref()
    }

    /// Checks a change of the ground and returns it in storable form.
    pub fn stage_ground(&self, edit: GroundEdit) -> ComfortResult<WorldEdit> {
        self.with_ground(&edit)?;
        Ok(WorldEdit::of_ground(self, edit))
    }

    /// Adds a change of the ground to another edit, so that both happen or neither.
    pub fn join_ground(&self, edit: &mut WorldEdit, ground: GroundEdit) -> ComfortResult<()> {
        self.with_ground(&ground)?;
        edit.set_ground(ground)
    }

    pub(super) fn with_ground(&self, edit: &GroundEdit) -> ComfortResult<Ground> {
        let mut ground = self.ground.clone().unwrap_or(Ground {
            container: edit.container,
            next: 1,
            piles: BTreeMap::new(),
        });
        if ground.container != edit.container {
            return Err(ComfortError::conflict("the ground has another container"));
        }
        for (n, pile) in &edit.piles {
            match pile {
                Some(pile) => {
                    ground.next = ground.next.max(n.saturating_add(1));
                    ground.piles.insert(*n, *pile);
                }
                None => drop(ground.piles.remove(n)),
            }
        }
        ground.validate(self.dimensions())?;
        Ok(ground)
    }
}
