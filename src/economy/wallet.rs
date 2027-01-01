use crate::base::{AccountId, ComfortError, ComfortResult, CurrencyId, TransactionId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Currency {
    pub id: CurrencyId,
    pub name: String,
    pub symbol: String,
    /// Amounts are always minor units. This affects display only.
    pub decimals: u8,
    pub max_balance: u64,
    pub transferable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CurrencyRegistry(BTreeMap<CurrencyId, Currency>);

impl CurrencyRegistry {
    pub fn register(&mut self, currency: Currency) -> ComfortResult<()> {
        if currency.decimals > 9 || currency.max_balance == 0 || currency.name.trim().is_empty() {
            return Err(ComfortError::validation("invalid currency definition"));
        }
        if self.0.contains_key(&currency.id) {
            return Err(ComfortError::conflict(format!(
                "duplicate currency {}",
                currency.id
            )));
        }
        self.0.insert(currency.id.clone(), currency);
        Ok(())
    }
    pub fn get(&self, id: &CurrencyId) -> ComfortResult<&Currency> {
        self.0
            .get(id)
            .ok_or_else(|| ComfortError::not_found(format!("currency {id}")))
    }
    pub fn format(&self, id: &CurrencyId, amount: u64) -> ComfortResult<String> {
        let c = self.get(id)?;
        Ok(crate::text::format::currency(amount, c.decimals, &c.symbol))
    }
}

/// Party that can own money.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holder {
    Account(AccountId),
    /// Money set aside for a pending trade, named by the opening transaction.
    Escrow(TransactionId),
    /// Money an account has paid for something it did not get yet. Whatever is here after a
    /// crash goes back to that account.
    Aside(AccountId),
}

/// Balances plus the total ever issued, which must always agree.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Stored", into = "Stored")]
pub struct Wallets {
    balances: BTreeMap<(Holder, CurrencyId), u64>,
    issued: BTreeMap<CurrencyId, u64>,
}

/// JSON object keys must be strings, so balances are stored as a list.
#[derive(Serialize, Deserialize)]
struct Stored {
    balances: Vec<(Holder, CurrencyId, u64)>,
    issued: BTreeMap<CurrencyId, u64>,
}
impl From<Stored> for Wallets {
    fn from(s: Stored) -> Self {
        Self {
            balances: s
                .balances
                .into_iter()
                .map(|(h, c, n)| ((h, c), n))
                .collect(),
            issued: s.issued,
        }
    }
}
impl From<Wallets> for Stored {
    fn from(w: Wallets) -> Self {
        Self {
            balances: w
                .balances
                .into_iter()
                .map(|((h, c), n)| (h, c, n))
                .collect(),
            issued: w.issued,
        }
    }
}

impl Wallets {
    pub fn balance(&self, holder: Holder, currency: &CurrencyId) -> u64 {
        self.balances
            .get(&(holder, currency.clone()))
            .copied()
            .unwrap_or(0)
    }
    pub fn issued(&self, currency: &CurrencyId) -> u64 {
        self.issued.get(currency).copied().unwrap_or(0)
    }
    /// Currencies whose balances do not add up to the issued total.
    pub fn reconcile(&self) -> Vec<CurrencyId> {
        let mut sums: BTreeMap<&CurrencyId, u128> = self.issued.keys().map(|c| (c, 0)).collect();
        for ((_, currency), n) in &self.balances {
            *sums.entry(currency).or_default() += u128::from(*n);
        }
        sums.into_iter()
            .filter(|(c, sum)| *sum != u128::from(self.issued(c)))
            .map(|(c, _)| c.clone())
            .collect()
    }
    /// Everything that is set aside, see [`Holder::Aside`].
    pub fn aside(&self, currency: &CurrencyId) -> impl Iterator<Item = (AccountId, u64)> + '_ {
        let currency = currency.clone();
        self.balances.iter().filter_map(move |((h, c), n)| match h {
            Holder::Aside(account) if *c == currency => Some((*account, *n)),
            _ => None,
        })
    }
    pub(super) fn set(&mut self, holder: Holder, currency: CurrencyId, amount: u64) {
        if amount == 0 {
            self.balances.remove(&(holder, currency));
        } else {
            self.balances.insert((holder, currency), amount);
        }
    }
    pub(super) fn set_issued(&mut self, currency: CurrencyId, amount: u64) {
        self.issued.insert(currency, amount);
    }
}
