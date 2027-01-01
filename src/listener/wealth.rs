//! World Locks and Diamond Locks, with which players pay each other. Both are items of the bag,
//! so they can be dropped and traded. One Diamond Lock is a hundred World Locks.
use super::ledger::CAPACITY;
use super::*;

pub(super) const WORLD: u32 = 242;
pub(super) const DIAMOND: u32 = 1796;
/// Gems for a World Lock, as in the original.
pub(super) const PRICE: u16 = 2000;
/// World Locks in one Diamond Lock.
pub(super) const HUNDRED: u32 = 100;
/// The most that fits into one bag or machine, in World Locks.
pub(super) const MOST: u64 = (CAPACITY * HUNDRED + CAPACITY) as u64;

pub(super) fn goods() -> impl Iterator<Item = u16> {
    [WORLD as u16, DIAMOND as u16].into_iter()
}
pub(super) fn is_lock(raw: u32) -> bool {
    matches!(raw, WORLD | DIAMOND)
}

/// How many of each somebody has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Locks {
    pub world: u32,
    pub diamond: u32,
}
impl Locks {
    pub fn total(self) -> u64 {
        u64::from(self.world) + u64::from(self.diamond) * u64::from(HUNDRED)
    }
    /// The same locks with another total. Diamond Locks are broken or made only where that is
    /// necessary. None if it does not fit.
    pub fn with_total(self, total: u64) -> Option<Self> {
        if total > MOST {
            return None;
        }
        let total = total as u32;
        let least = total.saturating_sub(CAPACITY).div_ceil(HUNDRED);
        let diamond = self.diamond.min(total / HUNDRED).max(least);
        Some(Self {
            world: total - diamond * HUNDRED,
            diamond,
        })
    }
    /// After a tap on one of them: a hundred World Locks become a Diamond Lock, and back.
    pub fn changed(self, raw: u32) -> std::result::Result<Self, &'static str> {
        let (world, diamond) = match raw {
            WORLD if self.world < HUNDRED => {
                return Err("You need 100 World Locks for a Diamond Lock.")
            }
            WORLD => (self.world - HUNDRED, self.diamond + 1),
            _ if self.diamond == 0 => return Err("You don't have a Diamond Lock."),
            _ => (self.world + HUNDRED, self.diamond - 1),
        };
        match world.max(diamond) > CAPACITY {
            true => Err("You don't have room in your backpack!"),
            false => Ok(Self { world, diamond }),
        }
    }
}

pub(super) fn called(count: u64) -> String {
    format!("{count} World Lock{}", if count == 1 { "" } else { "s" })
}

impl Connections {
    pub(super) fn locks(&self, state: &EngineState, slot: usize) -> Locks {
        Locks {
            world: self.held(state, slot, WORLD),
            diamond: self.held(state, slot, DIAMOND),
        }
    }
    pub(super) async fn change_lock(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        raw: u32,
    ) -> ComfortResult<()> {
        if self.deal_of(account).is_some() {
            return Err(ComfortError::conflict("Finish your trade first."));
        }
        let ticket = self.ledger.change_lock_later(account, raw).await?;
        self.sync(state, account).await?;
        let text = match raw {
            WORLD => "You compressed 100 `2World Lock`` into a `2Diamond Lock``!",
            _ => "You shattered a `2Diamond Lock`` into 100 `2World Lock``!",
        };
        let mut all = vec![tools::Change::Answer(text.into())];
        if let Some((player, world)) = self.here(state, slot) {
            let frame = crate::logon::bubble(player.get() as i32, text);
            all.push(tools::Change::Frame { world, frame });
        }
        let all = all.into_iter().map(|change| tools::Unconfirmed {
            ticket,
            account,
            change,
        });
        self.unconfirmed.extend(all);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locks(world: u32, diamond: u32) -> Locks {
        Locks { world, diamond }
    }

    #[test]
    fn totals_are_kept_with_as_few_changes_as_possible() {
        // Paying takes World Locks first, then breaks a Diamond Lock.
        assert_eq!(locks(50, 2).with_total(245), Some(locks(45, 2)));
        assert_eq!(locks(50, 2).with_total(199), Some(locks(99, 1)));
        assert_eq!(locks(0, 1).with_total(0), Some(locks(0, 0)));
        // What does not fit as World Locks becomes Diamond Locks.
        assert_eq!(locks(190, 0).with_total(200), Some(locks(200, 0)));
        assert_eq!(locks(190, 0).with_total(201), Some(locks(101, 1)));
        assert_eq!(locks(0, 0).with_total(MOST), Some(locks(200, 200)));
        assert_eq!(locks(0, 0).with_total(MOST + 1), None);
        for have in [locks(0, 0), locks(7, 3), locks(200, 200)] {
            for total in 0..=MOST {
                let after = have.with_total(total).unwrap();
                assert_eq!(after.total(), total);
                assert!(after.world <= CAPACITY && after.diamond <= CAPACITY);
            }
        }
    }

    #[test]
    fn a_tap_changes_the_kind_and_never_the_worth() {
        assert_eq!(wares::price(WORLD as u16), Some(PRICE.into()));
        assert_eq!(locks(100, 0).changed(WORLD), Ok(locks(0, 1)));
        assert_eq!(locks(0, 1).changed(DIAMOND), Ok(locks(100, 0)));
        assert!(locks(99, 0).changed(WORLD).is_err() && locks(99, 0).changed(DIAMOND).is_err());
        assert!(locks(101, 1).changed(DIAMOND).is_err() && locks(200, 200).changed(WORLD).is_err());
        assert_eq!(
            (called(1), called(2)),
            ("1 World Lock".into(), "2 World Locks".into())
        );
    }
}
