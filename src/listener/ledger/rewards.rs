//! Rewards for missions.
use super::*;

/// What became of a reward.
#[derive(Debug, PartialEq)]
pub(in crate::listener) enum Reward {
    /// To be told once this batch is stored, with all gems of the player.
    Paid(u64, i32),
    /// The same reward was paid before. Only the note about it was lost.
    Known,
}

impl Ledger {
    /// Pays gems once for a key, however often it is asked to.
    pub async fn reward_later(
        &self,
        account: AccountId,
        key: &str,
        gems: u64,
    ) -> ComfortResult<Reward> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        // Opens the account, which begins with some gems.
        self.open_bag(state, account)?;
        let purse = state.economy.balance(account, &credit()) + gems;
        let tx = TransactionBuilder::new(key, "mission")?.deposit(account, &credit(), gems);
        let paid = state
            .economy
            .is_used(&crate::base::IdempotencyKey::parse(key)?);
        if !paid && purse > MOST_GEMS {
            return Err(ComfortError::limit_exceeded("You cannot hold more gems."));
        }
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        if prepared.is_replay() {
            return Ok(Reward::Known);
        }
        let ticket = self.absorb(state, prepared)?;
        Ok(Reward::Paid(ticket, crate::base::num::convert(purse)?))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{who, Dir};
    use super::*;

    #[tokio::test]
    async fn a_reward_is_paid_once_also_after_a_crash() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let key = "quest:1:garden-keeper:0";
        let before = ledger.bag(who(1)).await?.1;
        let first = ledger.reward_later(who(1), key, 50).await?;
        assert!(matches!(first, Reward::Paid(_, gems) if gems == before + 50));
        // Asked again before and after it was stored, and after a crash.
        assert_eq!(ledger.reward_later(who(1), key, 50).await?, Reward::Known);
        ledger.store_edits().await;
        assert_eq!(ledger.reward_later(who(1), key, 50).await?, Reward::Known);
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!(ledger.reward_later(who(1), key, 50).await?, Reward::Known);
        assert_eq!(ledger.bag(who(1)).await?.1, before + 50);
        // The same key never pays another amount or another player.
        assert!(ledger.reward_later(who(1), key, 51).await.is_err());
        assert!(ledger.reward_later(who(2), key, 50).await.is_err());
        Ok(())
    }
}
