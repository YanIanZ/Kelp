use crate::base::AccountId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Best score per account. Equal scores rank by who reached them first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leaderboard {
    capacity: usize,
    scores: BTreeMap<AccountId, (u64, u64)>,
}

impl Leaderboard {
    /// Keeps the best `capacity` accounts.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            scores: BTreeMap::new(),
        }
    }
    /// Returns whether this is a new personal best on the board.
    pub fn submit(&mut self, account: AccountId, score: u64, now: u64) -> bool {
        if self
            .scores
            .get(&account)
            .is_some_and(|(old, _)| *old >= score)
        {
            return false;
        }
        self.scores.insert(account, (score, now));
        if self.scores.len() > self.capacity {
            if let Some((last, ..)) = self.ranked().last().copied() {
                self.scores.remove(&last);
                return last != account;
            }
        }
        true
    }
    fn ranked(&self) -> Vec<(AccountId, u64, u64)> {
        let mut all: Vec<_> = self.scores.iter().map(|(a, (s, t))| (*a, *s, *t)).collect();
        all.sort_by_key(|(a, s, t)| (std::cmp::Reverse(*s), *t, *a));
        all
    }
    pub fn top(&self, n: usize) -> Vec<(AccountId, u64)> {
        self.ranked()
            .into_iter()
            .take(n)
            .map(|(a, s, _)| (a, s))
            .collect()
    }
    /// Starting at 1.
    pub fn rank(&self, account: AccountId) -> Option<usize> {
        self.ranked()
            .iter()
            .position(|(a, ..)| *a == account)
            .map(|i| i + 1)
    }
}
