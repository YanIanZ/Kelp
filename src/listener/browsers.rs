//! Browser logins and which game sessions they may end.
//!
//! Every login gets a number, and a later one a higher number. A logout ends sessions
//! up to the number of its own login, so one that arrives late cannot reach a newer
//! session. The token of a browser ends after 15 minutes, while play goes on. The last
//! token of the newest login therefore still works for a logout, and for nothing else.
//!
//! Logins can be stored, so that players do not type their password again after a restart.
//! Only digests are. A copy of them is of no use for logging in.
use crate::auth::same;
use comfort::prelude::*;
use ring::digest::{digest, SHA256};
use std::collections::BTreeMap;
use std::io::Read;

/// Accounts whose last token is kept. The oldest logins are forgotten first.
const KEPT: usize = 1024;
const MINUTE: u64 = 60_000;
pub(super) const SHORT: u64 = 15 * MINUTE;
pub(super) const DAY: u64 = 24 * 60 * MINUTE;

struct Login {
    number: u64,
    digest: [u8; 32],
    /// Time of day in milliseconds. Never moved by using the login.
    until: u64,
}

pub(super) struct Browsers {
    latest: BTreeMap<AccountId, Login>,
    number: u64,
    lasts: u64,
    stored: bool,
    changed: bool,
    #[cfg(test)]
    ahead: u64,
}

fn hash(token: &SecretValue) -> [u8; 32] {
    let digest = digest(&SHA256, token.expose_bytes());
    digest.as_ref().try_into().expect("SHA-256 has 32 bytes")
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn unknown() -> ComfortError {
    ComfortError::unauthorized("unknown browser session")
}

impl Browsers {
    /// Logins that end with the process.
    pub fn new(lasts: u64) -> Self {
        Self {
            latest: BTreeMap::new(),
            number: 0,
            lasts,
            stored: false,
            changed: false,
            #[cfg(test)]
            ahead: 0,
        }
    }
    /// Logins that outlive it. Damaged ones are refused, not emptied.
    pub fn restore(text: Option<&str>, lasts: u64) -> ComfortResult<Self> {
        let mut all = Self::new(lasts);
        for line in text.unwrap_or_default().lines() {
            let (id, login) =
                Self::parse(line).ok_or_else(|| ComfortError::storage("damaged kept logins"))?;
            all.number = all.number.max(login.number);
            all.latest.insert(id, login);
        }
        all.stored = true;
        Ok(all)
    }
    /// How many logins these are, if they are valid.
    pub fn count(text: &str) -> ComfortResult<usize> {
        Ok(Self::restore(Some(text), 0)?.latest.len())
    }
    fn parse(line: &str) -> Option<(AccountId, Login)> {
        let mut fields = line.split(' ');
        let id = AccountId::new(fields.next()?.parse().ok()?)?;
        let number = fields.next()?.parse().ok()?;
        let until = fields.next()?.parse().ok()?;
        let text = fields.next().filter(|t| t.len() == 64 && t.is_ascii())?;
        let mut digest = [0; 32];
        for (n, byte) in digest.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[2 * n..2 * n + 2], 16).ok()?;
        }
        let login = Login {
            number,
            digest,
            until,
        };
        fields.next().is_none().then_some((id, login))
    }

    /// What has to be stored since the last call.
    pub fn unsaved(&mut self) -> Option<String> {
        if !self.stored || !std::mem::take(&mut self.changed) {
            return None;
        }
        let line = |(id, l): (&AccountId, &Login)| {
            format!("{} {} {} {}\n", id.get(), l.number, l.until, hex(&l.digest))
        };
        Some(self.latest.iter().map(line).collect())
    }

    fn now(&self) -> u64 {
        let now = super::ledger::now_ms();
        #[cfg(test)]
        let now = now + self.ahead;
        now
    }
    /// The number of a login that begins now.
    pub fn next(&mut self) -> u64 {
        self.number += 1;
        self.number
    }
    /// A new token, which replaces every earlier one of the account.
    pub fn remember(&mut self, id: AccountId, login: u64) -> ComfortResult<SecretValue> {
        let until = self.now().saturating_add(self.lasts);
        self.keep(id, login, until)
    }
    /// The account logged in elsewhere without a browser, or logged out.
    pub fn forget(&mut self, id: AccountId) {
        self.changed |= self.latest.remove(&id).is_some();
    }
    /// Exchanges a token once, for the login that begins now. The end stays where it was.
    pub fn rotate(&mut self, old: &SecretValue) -> ComfortResult<(AccountId, u64, SecretValue)> {
        let (id, _) = self.ending(old)?;
        let until = self.latest.get(&id).map_or(0, |l| l.until);
        if until <= self.now() {
            return Err(unknown());
        }
        let login = self.next();
        Ok((id, login, self.keep(id, login, until)?))
    }
    /// What a logout with this token ends: an account, and logins up to a number.
    pub fn ending(&self, token: &SecretValue) -> ComfortResult<(AccountId, u64)> {
        let wanted = hash(token);
        let found = self.latest.iter().find(|(_, l)| same(&l.digest, &wanted));
        found.map(|(id, l)| (*id, l.number)).ok_or_else(unknown)
    }

    fn keep(&mut self, id: AccountId, number: u64, until: u64) -> ComfortResult<SecretValue> {
        let mut bytes = [0; 32];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .map_err(|_| ComfortError::internal("no randomness"))?;
        let token = SecretValue::new(format!("cf1.{}", hex(&bytes)).into_bytes());
        let login = Login {
            number,
            digest: hash(&token),
            until,
        };
        self.latest.insert(id, login);
        self.changed = true;
        if self.latest.len() > KEPT {
            let oldest = self.latest.iter().min_by_key(|(_, l)| l.number);
            if let Some(id) = oldest.map(|(id, _)| *id) {
                self.latest.remove(&id);
            }
        }
        Ok(token)
    }
    #[cfg(test)]
    pub fn pass(&mut self, minutes: u64) {
        self.ahead += minutes * MINUTE;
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
        let mut b = Browsers::new(SHORT);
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
        let mut b = Browsers::new(SHORT);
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

    #[test]
    fn kept_logins_survive_a_restart_until_their_day() -> ComfortResult<()> {
        let mut b = Browsers::restore(None, 30 * DAY)?;
        let login = b.next();
        let first = b.remember(who(7), login)?;
        let text = b.unsaved().expect("something changed");
        assert!(b.unsaved().is_none());
        let secret = std::str::from_utf8(first.expose_bytes()).unwrap();
        assert!(!text.contains(&secret[4..24]));
        assert_eq!(Browsers::count(&text)?, 1);

        let mut b = Browsers::restore(Some(&text), 30 * DAY)?;
        b.pass(29 * 24 * 60);
        let (id, next, second) = b.rotate(&first)?;
        assert!((id, b.rotate(&first).is_err()) == (who(7), true) && next > login);
        let text = b.unsaved().expect("the token was exchanged");
        // Using it does not make it last longer than what the password began.
        let mut b = Browsers::restore(Some(&text), 30 * DAY)?;
        b.pass(31 * 24 * 60);
        assert!(b.rotate(&second).is_err() && b.ending(&second).is_ok());
        b.forget(who(7));
        let text = b.unsaved().expect("the login was forgotten");
        assert!(Browsers::restore(Some(&text), DAY)?
            .ending(&second)
            .is_err());
        assert!(Browsers::restore(Some("7 1 nonsense"), DAY).is_err());
        Ok(())
    }
}
