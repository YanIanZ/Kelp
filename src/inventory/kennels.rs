use crate::base::AccountId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

/// What is known of the battle pets on the leash of an account, and of its fights. The pets
/// themselves are items in containers of the ledger.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kennel {
    pub names: [String; 2],
    /// Life that each has lost.
    pub hurt: [i32; 2],
    /// Which one comes first.
    pub first: usize,
    /// When all bandages are there again.
    pub bandaged: u64,
    /// One bit for each gym.
    pub badges: u8,
    pub wins: u32,
    /// Fights won in the grand tournament.
    pub titles: u32,
    /// The last day on which each gym, and then the tournament, gave a prize.
    pub paid: [u32; 7],
}

impl Kennel {
    pub const BANDAGES: u64 = 5;

    /// One comes back every hour.
    pub fn bandages(&self, now: u64) -> u64 {
        let missing = self.bandaged.saturating_sub(now).div_ceil(HOUR);
        Self::BANDAGES.saturating_sub(missing)
    }
    /// Milliseconds until there is one more. None if there are all.
    pub fn next_bandage(&self, now: u64) -> Option<u64> {
        let missing = self.bandaged.saturating_sub(now);
        (missing > 0).then(|| (missing - 1) % HOUR + 1)
    }
    /// Uses one up. False if there is none.
    pub fn bandage(&mut self, now: u64) -> bool {
        let any = self.bandages(now) > 0;
        if any {
            self.bandaged = self.bandaged.max(now) + HOUR;
            self.hurt = [0; 2];
        }
        any
    }
    /// Whether this one has a prize today, which it has given then.
    pub fn prize(&mut self, n: usize, now: u64) -> bool {
        let today = u32::try_from(now / DAY).unwrap_or(u32::MAX);
        let last = std::mem::replace(&mut self.paid[n], today);
        last != today
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kennels(BTreeMap<AccountId, Kennel>);

impl Kennels {
    pub fn of(&self, account: AccountId) -> Kennel {
        self.0.get(&account).cloned().unwrap_or_default()
    }
    pub fn set(&mut self, account: AccountId, kennel: Kennel) {
        match kennel == Kennel::default() {
            true => self.0.remove(&account),
            false => self.0.insert(account, kennel),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bandages_come_back_one_by_one() {
        let now = 1_800_000_000_000;
        let mut kennel = Kennel::default();
        assert_eq!((kennel.bandages(now), kennel.next_bandage(now)), (5, None));
        for left in (0..5).rev() {
            kennel.hurt = [30, 0];
            assert!(kennel.bandage(now));
            assert_eq!((kennel.bandages(now), kennel.hurt), (left, [0, 0]));
        }
        assert!(!kennel.bandage(now));
        assert_eq!(kennel.next_bandage(now), Some(HOUR));
        assert_eq!(kennel.bandages(now + HOUR - 1), 0);
        assert_eq!(kennel.bandages(now + HOUR), 1);
        assert_eq!(kennel.next_bandage(now + HOUR + 5), Some(HOUR - 5));
        assert_eq!(kennel.bandages(now + 9 * HOUR), 5);
    }

    #[test]
    fn a_prize_comes_once_a_day() {
        let now = 1_800_000_000_000;
        let mut kennel = Kennel::default();
        assert!(kennel.prize(2, now) && !kennel.prize(2, now + 1));
        assert!(kennel.prize(3, now) && kennel.prize(2, now + DAY));
        // Records of an older build have none of the newer parts.
        let old: Kennel = serde_json::from_str(r#"{"wins":3}"#).unwrap();
        assert_eq!((old.wins, old.badges), (3, 0));
        let mut all = Kennels::default();
        let who = AccountId::new(7).unwrap();
        all.set(who, kennel.clone());
        assert_eq!(all.of(who), kennel);
        all.set(who, Kennel::default());
        assert_eq!(all, Kennels::default());
    }
}
