//! Blocks that take several punches. Damage is only in memory: it heals within seconds, and
//! only the last punch is an edit that has to be stored.
use super::blocks::{Toughness, PUNCH};
use comfort::prelude::*;
use std::collections::BTreeMap;

/// Damaged tiles at once. 64 players who punch six times a second stay below it.
const LIMIT: usize = 4096;
pub(super) const FRAME: usize = 60;

struct Crack {
    /// The block that was hit. Another one in its place is whole.
    block: u32,
    /// Damage that it still takes, in the unit of the item file.
    left: u16,
    heals_at: u64,
    /// Until then another punch does not turn a machine again.
    rests_until: u64,
}

#[derive(Default)]
pub(super) struct Cracks {
    tough: BTreeMap<u32, Toughness>,
    open: BTreeMap<(WorldId, (u32, u32)), Crack>,
}

impl Cracks {
    pub fn new(tough: BTreeMap<u32, Toughness>) -> Self {
        Self {
            tough,
            open: BTreeMap::new(),
        }
    }

    /// Counts a punch. True if it is the one that breaks the block. Then the damage stays
    /// until [`Self::forget`], so that a punch which cannot be stored is not lost.
    pub fn strike(
        &mut self,
        world: &WorldId,
        place: (u32, u32),
        (block, damage): (u32, u8),
        now: u64,
    ) -> bool {
        let Some(tough) = self.tough.get(&block) else {
            return true;
        };
        if self.open.len() >= LIMIT {
            self.open.retain(|_, c| c.heals_at > now);
        }
        let key = (world.clone(), place);
        let hurt = self.open.get(&key);
        let hit = hurt.filter(|c| c.block == block && c.heals_at > now);
        let left = hit.map_or(u16::from(tough.punches) * u16::from(PUNCH), |c| c.left);
        let rests_until = hit.map_or(0, |c| c.rests_until);
        let damage = u16::from(damage.max(1));
        let last = left <= damage;
        if self.open.len() < LIMIT || hurt.is_some() {
            let crack = Crack {
                block,
                left: if last { left } else { left - damage },
                heals_at: now.saturating_add(u64::from(tough.heals_after) * 1000),
                rests_until,
            };
            self.open.insert(key, crack);
        }
        last
    }

    /// Whether a machine that was just hit turns. After that it rests, so that whoever breaks
    /// it does not make everything flicker.
    pub fn turns(&mut self, world: &WorldId, place: (u32, u32), now: u64) -> bool {
        const REST: u64 = 1000;
        let Some(crack) = self.open.get_mut(&(world.clone(), place)) else {
            return true;
        };
        let ready = crack.rests_until <= now;
        if ready {
            crack.rests_until = now.saturating_add(REST);
        }
        ready
    }

    pub fn forget(&mut self, world: &WorldId, place: (u32, u32)) {
        self.open.remove(&(world.clone(), place));
    }
}

/// Lets clients draw one more crack.
pub(super) fn frame(player: PlayerId, (x, y): (u32, u32), damage: u8) -> [u8; FRAME] {
    let mut hit = [0u8; FRAME];
    hit[0] = 4;
    hit[4] = 8;
    hit[8..12].copy_from_slice(&(player.get() as u32).to_le_bytes());
    hit[24..28].copy_from_slice(&u32::from(damage).to_le_bytes());
    hit[28..32].copy_from_slice(&(x as f32).to_le_bytes());
    hit[32..36].copy_from_slice(&(y as f32).to_le_bytes());
    hit[48..52].copy_from_slice(&x.to_le_bytes());
    hit[52..56].copy_from_slice(&y.to_le_bytes());
    hit
}

/// Lets clients roll a dice until it shows a face, counted from zero. It is a punch without damage.
pub(super) fn roll(player: PlayerId, place: (u32, u32), face: u8) -> [u8; FRAME] {
    let mut hit = frame(player, place, 0);
    hit[7] = face;
    hit
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cracks() -> (Cracks, WorldId) {
        let tough = Toughness {
            punches: 3,
            heals_after: 8,
        };
        let world = WorldId::parse("HARBOR").unwrap();
        (Cracks::new([(2, tough), (10, tough)].into()), world)
    }

    #[test]
    fn a_machine_rests_between_two_turns() {
        let (mut c, w) = cracks();
        let mut hit = |now| {
            c.strike(&w, (1, 2), (2, PUNCH), now);
            c.turns(&w, (1, 2), now)
        };
        assert_eq!([hit(5), hit(900), hit(1005)], [true, false, true]);
        // Once it is whole again nothing is left of that.
        assert!(hit(20_000));
    }

    #[test]
    fn the_last_punch_breaks_and_can_be_repeated_until_it_is_stored() {
        let (mut c, w) = cracks();
        let punches: Vec<_> = (0..4)
            .map(|n| c.strike(&w, (1, 2), (2, PUNCH), n))
            .collect();
        assert_eq!(punches, [false, false, true, true]);
        c.forget(&w, (1, 2));
        assert!(!c.strike(&w, (1, 2), (2, PUNCH), 5));
        // Blocks without a known toughness break at once.
        assert!(c.strike(&w, (1, 2), (99, PUNCH), 5));
    }

    #[test]
    fn tools_dig_faster_and_a_beam_is_weaker() {
        let punches = |damage| {
            let (mut c, w) = cracks();
            (1..)
                .find(|n| c.strike(&w, (1, 2), (2, damage), *n))
                .unwrap()
        };
        assert_eq!([4, 6, 9, 200].map(punches), [5, 3, 2, 1]);
    }

    #[test]
    fn damage_heals_and_belongs_to_one_block_in_one_place() {
        let (mut c, w) = cracks();
        assert!(!c.strike(&w, (1, 2), (2, PUNCH), 0) && !c.strike(&w, (1, 2), (2, PUNCH), 7_999));
        // Every punch starts the time again, and then the block is whole.
        assert!(!c.strike(&w, (1, 2), (2, PUNCH), 15_999));
        assert!(!c.strike(&w, (1, 2), (2, PUNCH), 16_000));
        assert!(!c.strike(&w, (1, 2), (10, PUNCH), 16_001));
        assert!(!c.strike(&w, (2, 2), (10, PUNCH), 16_001));
        let other = WorldId::parse("REEF").unwrap();
        assert!(!c.strike(&other, (1, 2), (10, PUNCH), 16_002));
        assert!(
            !c.strike(&w, (1, 2), (10, PUNCH), 16_002) && c.strike(&w, (1, 2), (10, PUNCH), 16_003)
        );
    }

    #[test]
    fn the_number_of_damaged_tiles_is_bounded() {
        let (mut c, w) = cracks();
        for x in 0..LIMIT as u32 + 50 {
            c.strike(&w, (x, 0), (2, PUNCH), 0);
        }
        assert_eq!(c.open.len(), LIMIT);
        assert!(!c.strike(&w, (0, 1), (2, PUNCH), 9_000));
        assert_eq!(c.open.len(), 1);
    }
}
