//! Browser logins and which game sessions they may end.
//!
//! Every login gets a number, and a later one a higher number. A logout ends sessions
//! up to the number of its own login, so one that arrives late cannot reach a newer
//! session. The token of a browser ends after 15 minutes, while play goes on. The last
//! token of the newest login therefore still works for a logout, and for nothing else.
use crate::auth::{same, Sessions};
use comfort::prelude::*;
use std::collections::BTreeMap;

/// Accounts whose last token is kept. The oldest logins are forgotten first and lose
/// only the late logout.
const KEPT: usize = 1024;

pub(super) struct Browsers {
    live: Sessions,
    latest: BTreeMap<AccountId, (u64, SecretValue)>,
    number: u64,
}

impl Browsers {
    pub fn new(capacity: usize) -> ComfortResult<Self> {
        Ok(Self {
            live: Sessions::new(capacity)?,
            latest: BTreeMap::new(),
            number: 0,
        })
    }
    /// The number of a login that begins now.
    pub fn next(&mut self) -> u64 {
        self.number += 1;
        self.number
    }
    /// A new token, which replaces every earlier one of the account.
    pub fn remember(&mut self, id: AccountId, login: u64) -> ComfortResult<SecretValue> {
        let token = self.live.issue_verified(id)?;
        self.keep(id, login, &token);
        Ok(token)
    }
    /// The account logged in elsewhere without a browser, or logged out.
    pub fn forget(&mut self, id: AccountId) {
        self.live.revoke_account(id);
        self.latest.remove(&id);
    }
    /// Exchanges a token once, for the login that begins now.
    pub fn rotate(&mut self, old: &SecretValue) -> ComfortResult<(AccountId, u64, SecretValue)> {
        let id = self.live.authorize(old, Permission::GameplayConnect)?;
        let token = self.live.reconnect(old)?;
        let login = self.next();
        self.keep(id, login, &token);
        Ok((id, login, token))
    }
    /// What a logout with this token ends: an account, and logins up to a number.
    pub fn ending(&self, token: &SecretValue) -> ComfortResult<(AccountId, u64)> {
        let found = self
            .latest
            .iter()
            .find(|(_, (_, kept))| same(kept.expose_bytes(), token.expose_bytes()));
        found
            .map(|(id, (login, _))| (*id, *login))
            .ok_or_else(|| ComfortError::unauthorized("unknown browser session"))
    }

    fn keep(&mut self, id: AccountId, login: u64, token: &SecretValue) {
        self.latest.insert(id, (login, token.clone()));
        if self.latest.len() > KEPT {
            let oldest = self.latest.iter().min_by_key(|(_, (login, _))| *login);
            if let Some(id) = oldest.map(|(id, _)| *id) {
                self.latest.remove(&id);
            }
        }
    }
    #[cfg(test)]
    pub fn pass(&mut self, minutes: u64) {
        self.live.ahead += minutes * 60_000;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(n: u64) -> AccountId {
        AccountId::new(n).unwrap()
    }

    #[test]
    fn a_late_logout_ends_its_own_login_and_no_other() -> ComfortResult<()> {
        let mut b = Browsers::new(64)?;
        let login = b.next();
        let first = b.remember(who(1), login)?;
        b.pass(60);
        // Too old for a new ticket, still good for ending what it began.
        assert!(b.rotate(&first).is_err());
        assert_eq!(b.ending(&first)?, (who(1), login));
        // A newer login in another browser makes it worthless, late or not.
        let newer = b.next();
        let second = b.remember(who(1), newer)?;
        assert!(newer > login && b.ending(&first).is_err());
        assert_eq!(b.ending(&second)?, (who(1), newer));
        // So does a login without a browser, and the logout itself.
        b.forget(who(1));
        assert!(b.ending(&second).is_err());
        assert!(b.ending(&SecretValue::new(b"anything".to_vec())).is_err());
        Ok(())
    }

    #[test]
    fn exchanged_tokens_are_spent_and_what_is_kept_is_bounded() -> ComfortResult<()> {
        let mut b = Browsers::new(2048)?;
        let login = b.next();
        let old = b.remember(who(1), login)?;
        let (id, next, new) = b.rotate(&old)?;
        assert_eq!((id, next), (who(1), login + 1));
        assert!(b.rotate(&old).is_err() && b.ending(&old).is_err());
        assert_eq!(b.ending(&new)?, (who(1), next));
        for n in 2..=KEPT as u64 + 1 {
            let login = b.next();
            b.remember(who(n), login)?;
        }
        assert_eq!(b.latest.len(), KEPT);
        assert!(b.ending(&new).is_err(), "the oldest login is forgotten");
        Ok(())
    }
}
