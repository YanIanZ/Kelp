//! The price of an announcement, and its return (R01.03). One entry takes the price and names
//! the line, so the line and the price cannot be lost apart.
use super::*;

/// What became of the price of a line that was taken back.
#[derive(Debug, PartialEq)]
pub(in crate::listener) enum Returned {
    /// To be told once this batch is stored, with all gems of the player.
    Paid(u64, i32),
    /// The price was given back before. Only the note about it was lost.
    Known,
}

impl Ledger {
    /// Takes the price of an announcement out of the purse, once for a key. A key that was
    /// used before is refused, so a repeated request cannot take the price twice.
    pub async fn price_later(&self, account: AccountId, key: &str) -> ComfortResult<(u64, i32)> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        self.open_bag(state, account)?;
        let gems = super::super::announce::PRICE;
        let purse = state.economy.balance(account, &credit());
        if purse < gems {
            return Err(ComfortError::conflict("You don't have enough gems."));
        }
        let tx = TransactionBuilder::new(key, "announcement")?.withdraw(account, &credit(), gems);
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        let ticket = self.absorb(state, prepared)?;
        let purse = crate::base::num::convert(state.economy.balance(account, &credit()))?;
        Ok((ticket, purse))
    }

    /// Whether the price of this announcement is stored, even if its receipt was archived.
    pub async fn announce_paid(&self, key: &str) -> bool {
        let Ok(parsed) = IdempotencyKey::parse(key) else {
            return false;
        };
        let state = self.state.lock().await;
        state.economy.is_used(&parsed)
    }

    /// Gives back the price of every announcement whose line is not in `known`, once each.
    /// A server that stopped between the price and the line leaves such an entry behind.
    pub async fn recover_announcements(&self, known: &[String]) -> ComfortResult<usize> {
        let mut orphaned = Vec::new();
        {
            let guard = self.state.lock().await;
            for receipt in guard.economy.all_receipts() {
                let key = receipt.key.as_str();
                if receipt.reason != "announcement"
                    || !key.starts_with("announce:")
                    || key.ends_with(":back")
                {
                    continue;
                }
                if known.iter().any(|k| k == key) {
                    continue;
                }
                let account = receipt.entries.iter().find_map(|entry| match entry {
                    Entry::Money {
                        from: Some(Holder::Account(account)),
                        ..
                    } => Some(*account),
                    _ => None,
                });
                if let Some(account) = account {
                    orphaned.push((account, key.to_owned()));
                }
            }
        }
        let mut done = 0;
        for (account, key) in orphaned {
            if let Ok(Returned::Paid(..)) = self.unpay(account, &key).await {
                done += 1;
            }
        }
        Ok(done)
    }

    /// Gives the price of an announcement back once for a key. A key that was returned before
    /// is refused, so a cancel that is asked twice pays back once.
    pub async fn unpay(&self, account: AccountId, key: &str) -> ComfortResult<Returned> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        self.open_bag(state, account)?;
        let gems = super::super::announce::PRICE;
        let purse = state.economy.balance(account, &credit()) + gems;
        // The return has its own key, so it does not clash with the price that was taken.
        let back = format!("{key}:back");
        let tx = TransactionBuilder::new(&back, "announcement")?.deposit(account, &credit(), gems);
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        if prepared.is_replay() {
            return Ok(Returned::Known);
        }
        if purse > MOST_GEMS {
            return Err(ComfortError::limit_exceeded("You cannot hold more gems."));
        }
        let ticket = self.absorb(state, prepared)?;
        Ok(Returned::Paid(ticket, crate::base::num::convert(purse)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_return_names_the_entry_and_the_purse() {
        assert_eq!(Returned::Paid(3, 100), Returned::Paid(3, 100));
        assert_ne!(Returned::Paid(3, 100), Returned::Known);
    }
}
