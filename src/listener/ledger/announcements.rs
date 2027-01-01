//! Gems for something that comes a little later, such as an announcement. Until then they are
//! set aside as a balance of their own, so a crash can neither lose them nor pay them back
//! twice: what is still aside when the server starts was paid for nothing.
use super::*;

impl Ledger {
    /// Moves gems of a player and tells all that are left in the purse.
    fn shift(
        &self,
        state: &mut State,
        account: AccountId,
        (from, to): (Holder, Option<Holder>),
        gems: u64,
    ) -> ComfortResult<(u64, i32)> {
        // Receipts are never counted down, so no key comes twice.
        let key = format!("aside:{}:{}", account.get(), state.economy.receipts());
        let tx = TransactionBuilder::new(&key, "announcement")?;
        let tx = tx.money(Some(from), to, &credit(), gems);
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        let ticket = self.absorb(state, prepared)?;
        let purse = state.economy.balance(account, &credit());
        Ok((ticket, crate::base::num::convert(purse)?))
    }

    pub async fn set_aside(&self, account: AccountId, gems: u64) -> ComfortResult<(u64, i32)> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        self.open_bag(state, account)?;
        if state.economy.balance(account, &credit()) < gems {
            return Err(ComfortError::conflict("You don't have enough gems."));
        }
        let way = (Holder::Account(account), Some(Holder::Aside(account)));
        self.shift(state, account, way, gems)
    }
    /// The player did not get it after all.
    pub async fn take_back(&self, account: AccountId, gems: u64) -> ComfortResult<(u64, i32)> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let way = (Holder::Aside(account), Some(Holder::Account(account)));
        self.shift(state, account, way, gems)
    }
    /// The player got it, so the gems are gone.
    pub async fn spend_aside(&self, account: AccountId, gems: u64) -> ComfortResult<(u64, i32)> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        self.shift(state, account, (Holder::Aside(account), None), gems)
    }
    /// Gives back all that an earlier run of the server left aside.
    pub async fn return_aside(&self) -> ComfortResult<usize> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        let left: Vec<_> = state.economy.wallets().aside(&credit()).collect();
        for &(account, gems) in &left {
            let way = (Holder::Aside(account), Some(Holder::Account(account)));
            self.shift(state, account, way, gems)?;
        }
        Ok(left.len())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{who, Dir};
    use super::*;

    #[tokio::test]
    async fn gems_set_aside_are_spent_or_come_back_once() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let purse = |ledger: Ledger| async move { (ledger.bag(who(1)).await.unwrap().1, ledger) };
        let (before, ledger) = purse(ledger).await;
        assert!(ledger.set_aside(who(1), 1_000_000).await.is_err());
        assert!(ledger.take_back(who(1), 25).await.is_err(), "nothing aside");
        // Spent: a restart gives nothing back, also long after it.
        assert_eq!(ledger.set_aside(who(1), 25).await?.1, before - 25);
        ledger.spend_aside(who(1), 25).await?;
        assert!(ledger.take_back(who(1), 25).await.is_err(), "spent already");
        ledger.store_edits().await;
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!(ledger.return_aside().await?, 0);
        // Killed before it was spent: it comes back once, without any receipt.
        ledger.set_aside(who(1), 25).await?;
        ledger.store_edits().await;
        drop(ledger);
        let ledger = dir.open().await;
        ledger.archive_receipts(0).await;
        assert_eq!(ledger.return_aside().await?, 1);
        assert_eq!(ledger.return_aside().await?, 0);
        ledger.store_edits().await;
        drop(ledger);
        let (after, ledger) = purse(dir.open().await).await;
        assert_eq!(after, before - 25);
        assert_eq!(ledger.return_aside().await?, 0);
        assert!(ledger
            .state
            .lock()
            .await
            .economy
            .wallets()
            .reconcile()
            .is_empty());
        Ok(())
    }
}
