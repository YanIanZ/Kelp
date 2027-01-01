use crate::base::AccountId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Level, experience towards the next one, and time played.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Standing {
    pub level: u32,
    pub experience: u64,
    pub seconds: u64,
}
impl Default for Standing {
    fn default() -> Self {
        Self {
            level: 1,
            experience: 0,
            seconds: 0,
        }
    }
}
impl Standing {
    pub const HIGHEST: u32 = 1000;

    /// What the current level costs.
    pub fn needed(&self) -> u64 {
        let level = u64::from(self.level);
        50 * (level * level + 2)
    }
}

/// How far every account has come.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    accounts: BTreeMap<AccountId, Standing>,
    /// Names of worlds, the last visit first.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    visits: BTreeMap<AccountId, Vec<String>>,
}
impl Progress {
    /// So many worlds the menu lists as visited.
    pub const VISITS: usize = 10;

    pub fn visits(&self, account: AccountId) -> &[String] {
        self.visits.get(&account).map_or(&[], |v| v)
    }
    /// Puts a world first. Returns whether that changed anything.
    pub fn visit(&mut self, account: AccountId, world: &str) -> bool {
        let all = self.visits.entry(account).or_default();
        if all.first().is_some_and(|w| w == world) {
            return false;
        }
        all.retain(|w| w != world);
        all.insert(0, world.into());
        all.truncate(Self::VISITS);
        true
    }
    pub fn of(&self, account: AccountId) -> Standing {
        self.accounts.get(&account).copied().unwrap_or_default()
    }
    /// Adds experience and returns the new level if there is one. Each level costs its own
    /// amount. At the highest level nothing more is counted.
    pub fn gain(&mut self, account: AccountId, experience: u64) -> Option<u32> {
        let standing = self.accounts.entry(account).or_default();
        let before = standing.level;
        if before >= Standing::HIGHEST {
            return None;
        }
        standing.experience = standing.experience.saturating_add(experience);
        while standing.level < Standing::HIGHEST && standing.experience >= standing.needed() {
            standing.experience -= standing.needed();
            standing.level += 1;
        }
        (standing.level > before).then_some(standing.level)
    }
    pub fn played(&mut self, account: AccountId, seconds: u64) {
        let standing = self.accounts.entry(account).or_default();
        standing.seconds = standing.seconds.saturating_add(seconds);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_level_costs_its_own_amount_up_to_the_last() {
        let who = AccountId::new(1).unwrap();
        let mut p = Progress::default();
        // 150 for the first level, 300 for the second.
        assert_eq!((p.gain(who, 149), p.gain(who, 1)), (None, Some(2)));
        assert_eq!((p.of(who).experience, p.of(who).needed()), (0, 300));
        assert_eq!(p.gain(who, 300 + 550 + 7), Some(4));
        assert_eq!(p.of(who).experience, 7);
        assert_eq!(p.gain(who, u64::MAX), Some(Standing::HIGHEST));
        assert_eq!(p.gain(who, u64::MAX), None);
        p.played(who, 90);
        assert_eq!(p.of(who).seconds, 90);
        assert_eq!(p.of(AccountId::new(2).unwrap()), Standing::default());
    }

    #[test]
    fn visited_worlds_are_listed_once_and_old_records_have_none() {
        let who = AccountId::new(1).unwrap();
        let mut p = Progress::default();
        for n in 0..12 {
            assert!(p.visit(who, &format!("W{n}")));
        }
        assert!(!p.visit(who, "W11") && p.visit(who, "W5"));
        let all = p.visits(who);
        assert_eq!(
            (all.len(), &*all[0], &*all[1]),
            (Progress::VISITS, "W5", "W11")
        );
        assert_eq!(all.iter().filter(|w| *w == "W5").count(), 1);
        let old: Progress = serde_json::from_str(r#"{"accounts":{}}"#).unwrap();
        assert!(old.visits(who).is_empty());
    }
}
