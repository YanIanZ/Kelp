use crate::base::{AccountId, ComfortError, ComfortResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

fn pair(a: AccountId, b: AccountId) -> (AccountId, AccountId) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Friendships and ignore lists. A friendship is one entry for both sides, so it
/// cannot become one-sided.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relations {
    friends: BTreeSet<(AccountId, AccountId)>,
    /// From and to.
    requests: BTreeSet<(AccountId, AccountId)>,
    /// Who ignores whom.
    ignored: BTreeSet<(AccountId, AccountId)>,
}

impl Relations {
    pub const MAX_FRIENDS: usize = 200;
    const MAX_REQUESTS: usize = 50;

    pub fn are_friends(&self, a: AccountId, b: AccountId) -> bool {
        self.friends.contains(&pair(a, b))
    }
    pub fn friends(&self, of: AccountId) -> impl Iterator<Item = AccountId> + '_ {
        self.friends.iter().filter_map(move |(a, b)| {
            if *a == of {
                Some(*b)
            } else {
                (*b == of).then_some(*a)
            }
        })
    }
    pub fn requests_to(&self, to: AccountId) -> impl Iterator<Item = AccountId> + '_ {
        self.requests
            .iter()
            .filter(move |(_, t)| *t == to)
            .map(|(from, _)| *from)
    }
    pub fn ignores(&self, who: AccountId, whom: AccountId) -> bool {
        self.ignored.contains(&(who, whom))
    }

    pub fn ignored(&self, by: AccountId) -> impl Iterator<Item = AccountId> + '_ {
        let mine = self.ignored.iter().filter(move |(who, _)| *who == by);
        mine.map(|(_, whom)| *whom)
    }

    /// Sends a request, or accepts the one the other side already sent. Returns
    /// whether they are friends now. An ignored sender is not told.
    pub fn request(&mut self, from: AccountId, to: AccountId) -> ComfortResult<bool> {
        if from == to || self.are_friends(from, to) {
            return Err(ComfortError::conflict("cannot send this request"));
        }
        if [from, to]
            .iter()
            .any(|a| self.friends(*a).count() >= Self::MAX_FRIENDS)
        {
            return Err(ComfortError::limit_exceeded("friend list is full"));
        }
        if self.ignores(to, from) {
            return Ok(false);
        }
        if self.requests.remove(&(to, from)) {
            self.requests.remove(&(from, to));
            self.friends.insert(pair(from, to));
            return Ok(true);
        }
        if self.requests.iter().filter(|(f, _)| *f == from).count() >= Self::MAX_REQUESTS {
            return Err(ComfortError::limit_exceeded("too many open requests"));
        }
        self.requests.insert((from, to));
        Ok(false)
    }
    pub fn decline(&mut self, to: AccountId, from: AccountId) -> bool {
        self.requests.remove(&(from, to))
    }
    pub fn unfriend(&mut self, a: AccountId, b: AccountId) -> bool {
        self.friends.remove(&pair(a, b))
    }
    /// Also ends a friendship and removes open requests in both directions.
    pub fn ignore(&mut self, who: AccountId, whom: AccountId) -> ComfortResult<()> {
        if who == whom {
            return Err(ComfortError::validation("cannot ignore yourself"));
        }
        self.unfriend(who, whom);
        self.requests.remove(&(who, whom));
        self.requests.remove(&(whom, who));
        self.ignored.insert((who, whom));
        Ok(())
    }
    pub fn unignore(&mut self, who: AccountId, whom: AccountId) -> bool {
        self.ignored.remove(&(who, whom))
    }
}
