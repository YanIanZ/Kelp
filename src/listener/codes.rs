//! Codes that an operator gives away. One code is one payment to one account.
//!
//! `KELP_CODES` names a private file with a code and its gems on each line. Only fingerprints
//! are kept, in memory and as the key of the payment, so no log and no backup has a code.
use super::hub::{say, Reply};
use super::ledger::rewards::Reward;
use super::tools::{Change, Unconfirmed};
use super::*;
use crate::base::RateLimiter;
use crate::integrations::registry::sha256;
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;

const MOST: usize = 10_000;
const GEMS: std::ops::RangeInclusive<u64> = 1..=10_000;
/// Says the same of a wrong code and of one that somebody else has used.
const INVALID: &str = "This code is not valid, or it was used.";

pub(super) struct Codes {
    gems: HashMap<String, u64>,
    tries: RateLimiter<AccountId>,
}

/// Capital letters and dashes make no difference. Short codes could be guessed.
fn fingerprint(code: &str) -> Option<String> {
    let plain: String = code.chars().filter(|c| *c != '-').collect();
    let fits = (12..=40).contains(&plain.len());
    let fits = fits && plain.bytes().all(|b| b.is_ascii_alphanumeric());
    fits.then(|| sha256(plain.to_ascii_uppercase().as_bytes()))
}

impl Codes {
    pub fn none() -> ComfortResult<Self> {
        Ok(Self {
            gems: HashMap::new(),
            tries: RateLimiter::new(5, 60_000, 10_000)?,
        })
    }
    pub fn from_env() -> ComfortResult<Self> {
        let Some(path) = std::env::var_os("KELP_CODES") else {
            return Self::none();
        };
        let bad = |e: io::Error| ComfortError::config(format!("KELP_CODES: {e}"));
        let meta = std::fs::symlink_metadata(&path).map_err(bad)?;
        if !meta.is_file() || meta.mode() & 0o077 != 0 || meta.len() > 1 << 20 {
            let text = "KELP_CODES has to be a small file that only you can read (mode 600)";
            return Err(ComfortError::config(text));
        }
        Self::parse(&std::fs::read_to_string(path).map_err(bad)?)
    }
    fn parse(text: &str) -> ComfortResult<Self> {
        let mut codes = Self::none()?;
        for (n, line) in text.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            // Names the line and never the code.
            let bad = |what| ComfortError::config(format!("KELP_CODES, line {}: {what}", n + 1));
            let (code, gems) = line.split_once(' ').ok_or_else(|| bad("CODE GEMS"))?;
            let gems = gems.trim().parse().ok().filter(|g| GEMS.contains(g));
            let gems = gems.ok_or_else(|| bad("1 to 10000 gems"))?;
            let code = fingerprint(code).ok_or_else(|| bad("12 to 40 letters and digits"))?;
            if codes.gems.insert(code, gems).is_some() {
                return Err(bad("the same code twice"));
            }
            if codes.gems.len() > MOST {
                return Err(bad("too many codes"));
            }
        }
        Ok(codes)
    }
    pub fn are_there(&self) -> bool {
        !self.gems.is_empty()
    }
}

/// An address that players may see, or nothing if the operator has not set one.
pub(super) fn community() -> ComfortResult<Option<String>> {
    let Ok(url) = std::env::var("KELP_COMMUNITY_URL") else {
        return Ok(None);
    };
    checked(&url).map(Some)
}
fn checked(url: &str) -> ComfortResult<String> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~/".contains(&b);
    match url.strip_prefix("https://") {
        Some(rest) if (4..=100).contains(&rest.len()) && rest.bytes().all(plain) => Ok(url.into()),
        _ => Err(ComfortError::config(
            "KELP_COMMUNITY_URL has to be a short address with https",
        )),
    }
}

impl Connections {
    pub(super) async fn redeem(
        &mut self,
        account: AccountId,
        code: &str,
        now: u64,
    ) -> ComfortResult<Reply> {
        let codes = &mut self.hub.codes;
        if !codes.tries.allow(&account, now) {
            return Err(ComfortError::rate_limited("Too many tries. Wait a minute."));
        }
        let code = fingerprint(code).and_then(|c| Some((*codes.gems.get(&c)?, c)));
        let (gems, code) = code.ok_or_else(|| ComfortError::not_found(INVALID))?;
        let key = format!("code:{code}");
        let paid = self.ledger.reward_later(account, &key, gems).await;
        let paid = paid.map_err(|e| match e.kind() {
            // The key belongs to a payment to somebody else.
            crate::base::ErrorKind::Conflict => ComfortError::not_found(INVALID),
            _ => e,
        })?;
        let Reward::Paid(ticket, purse) = paid else {
            return say("You have used this code already.");
        };
        let told = Change::Answer(format!("The code gave you {gems} gems."));
        let changes = [told, Change::Purse(purse)];
        self.unconfirmed.extend(changes.map(|change| Unconfirmed {
            ticket,
            account,
            change,
        }));
        say("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_code_pays_one_account_once() -> Result<()> {
        let mut slots = super::super::tests::connections().await?;
        let (_, [a, b]) = Store::with(&slots.ledger, ["Alpha", "Bravo"]).await?;
        slots.hub.codes = Codes::parse("# spring\nSPRING-2026-ABCD 25\n\nOTHERCODE12345 5\n")?;
        let before = slots.ledger.bag(a).await?.1;
        slots.redeem(a, "spring2026abcd", 0).await?;
        let Reply::Line(again) = slots.redeem(a, "SPRING-2026-ABCD", 1).await? else {
            panic!("a line")
        };
        assert!(again.contains("already"));
        assert_eq!(slots.ledger.bag(a).await?.1, before + 25);
        // Somebody else learns no more than from a wrong code.
        let mut told = Vec::new();
        for code in ["SPRING-2026-ABCD", "WRONGCODE12345", "short"] {
            told.push(slots.redeem(b, code, 2).await.err().unwrap());
        }
        assert!(told.iter().all(|e| e.message() == INVALID), "{told:?}");
        assert_eq!(slots.ledger.bag(b).await?.1, before);
        for _ in 0..2 {
            assert!(slots.redeem(b, "x", 3).await.is_err());
        }
        let limited = slots.redeem(b, "OTHERCODE12345", 4).await.err().unwrap();
        assert!(limited.message().contains("Too many"));
        Ok(())
    }

    #[test]
    fn a_file_with_a_mistake_is_refused_without_showing_the_code() {
        for bad in [
            "SECRETCODE1234",
            "SECRETCODE1234 0",
            "SECRETCODE1234 10001",
            "SHORT 5",
            "SECRETCODE1234 5\nsecretcode-1234 6",
        ] {
            let error = Codes::parse(bad).err().unwrap();
            assert!(!error.message().to_uppercase().contains("SECRET"));
        }
        assert!(checked("https://example.org/kelp").is_ok());
        for bad in ["http://example.org", "https://a|b.org", "https://x"] {
            assert!(checked(bad).is_err());
        }
    }
}
