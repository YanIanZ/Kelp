use crate::base::{AccountId, ComfortError, ComfortResult, ContainerId};
use crate::economy::{Bundle, TransactionBuilder};

#[derive(Clone, Debug)]
struct Side {
    account: AccountId,
    bag: ContainerId,
    offer: Bundle,
    accepted: bool,
}

/// Direct exchange between two players. Any change of an offer withdraws both
/// acceptances, and accepting names the version that was shown, so nobody can
/// swap an item at the last moment.
///
/// Items are identified by kind. Stacks with different metadata are chosen by
/// the inventory, so let players trade items such as worn tools only one kind at
/// a time. Both sides need room for what they receive before giving their part.
#[derive(Clone, Debug)]
pub struct Trade {
    key: String,
    sides: [Side; 2],
    version: u32,
}

impl Trade {
    /// `id` must be unique for all time, for example derived from a sequence.
    pub fn new(
        id: &str,
        a: (AccountId, ContainerId),
        b: (AccountId, ContainerId),
    ) -> ComfortResult<Self> {
        if a.0 == b.0 || a.1 == b.1 {
            return Err(ComfortError::validation("trade needs two players"));
        }
        let key = format!("trade:{id}");
        TransactionBuilder::new(&key, "trade")?;
        Ok(Self {
            key,
            sides: [a, b].map(|(account, bag)| Side {
                account,
                bag,
                offer: Bundle::default(),
                accepted: false,
            }),
            version: 0,
        })
    }
    fn side(&mut self, account: AccountId) -> ComfortResult<&mut Side> {
        self.sides
            .iter_mut()
            .find(|s| s.account == account)
            .ok_or_else(|| ComfortError::forbidden("not part of this trade"))
    }
    /// What a participant gives.
    pub fn offered(&self, account: AccountId) -> Option<&Bundle> {
        let side = self.sides.iter().find(|s| s.account == account)?;
        Some(&side.offer)
    }
    pub fn accepted(&self, account: AccountId) -> bool {
        let side = self.sides.iter().find(|s| s.account == account);
        side.is_some_and(|s| s.accepted)
    }
    /// Shown to both players together with the offers.
    pub fn version(&self) -> u32 {
        self.version
    }
    /// Replaces an offer and returns the new version.
    pub fn offer(&mut self, account: AccountId, offer: Bundle) -> ComfortResult<u32> {
        if offer.money.values().any(|n| *n == 0) || offer.items.values().any(|n| *n == 0) {
            return Err(ComfortError::validation("amounts must be positive"));
        }
        if offer.money.len() + offer.items.len() > 16 {
            return Err(ComfortError::limit_exceeded("too many kinds of items"));
        }
        self.side(account)?.offer = offer;
        self.sides.iter_mut().for_each(|s| s.accepted = false);
        self.version += 1;
        Ok(self.version)
    }
    /// Returns whether both sides have accepted.
    pub fn accept(&mut self, account: AccountId, version: u32) -> ComfortResult<bool> {
        let current = self.version;
        let side = self.side(account)?;
        if version != current {
            return Err(ComfortError::conflict("the offer has changed"));
        }
        side.accepted = true;
        Ok(self.sides.iter().all(|s| s.accepted))
    }
    /// The exchange, once both sides have accepted. Committing it checks that
    /// everything offered is still there and may change hands. Repeating it
    /// after a lost reply repeats the receipt.
    pub fn settle(&self) -> ComfortResult<TransactionBuilder> {
        let [a, b] = &self.sides;
        if !(a.accepted && b.accepted) {
            return Err(ComfortError::conflict("both players must accept"));
        }
        if a.offer.is_empty() && b.offer.is_empty() {
            return Err(ComfortError::validation("nothing to trade"));
        }
        let mut tx = TransactionBuilder::new(&self.key, "trade")?;
        for (from, to) in [(a, b), (b, a)] {
            for (currency, n) in &from.offer.money {
                tx = tx.pay(from.account, to.account, currency, *n);
            }
            for (item, n) in &from.offer.items {
                tx = tx.move_items(from.bag, to.bag, *item, *n);
            }
        }
        Ok(tx)
    }
}
