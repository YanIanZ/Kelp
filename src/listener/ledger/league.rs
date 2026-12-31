//! Atomic ledger item contributions for guild cycles (R07.03).
//!
//! Item contributions burn items from the player's backpack in one idempotent
//! ledger transaction. The durable receipt encodes `(cycle, guild_serial, points)`
//! in its reason so startup recovery can reconcile any contribution committed right
//! before a crash without double-counting or leaking across recreated guilds.
use super::market;
use super::*;
use crate::base::DefId;

/// Points for one of an item: ten, and ten more for each ten of its rarity.
pub(in crate::listener) fn worth(rarity: Option<u8>) -> u64 {
    10 + u64::from(rarity.unwrap_or(0) / 10) * 10
}

/// Result of a queued guild item contribution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::listener) struct Contributed {
    pub ticket: u64,
    pub receipt: u64,
    pub cycle: u64,
    pub guild_serial: u64,
    pub guild: DefId,
    pub account: AccountId,
    pub item: u32,
    pub count: u32,
    pub points: u64,
}

/// Durable contribution receipt reconstructed from the ledger on startup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::listener) struct ContribReceipt {
    pub receipt: u64,
    pub cycle: u64,
    pub guild_serial: u64,
    pub account: AccountId,
    pub points: u64,
    pub at: u64,
}

impl Ledger {
    fn contrib_reason(cycle: u64, guild_serial: u64, points: u64) -> String {
        format!("guild contrib {cycle} #{guild_serial} {points}")
    }

    fn parse_contrib_reason(reason: &str) -> Option<(u64, u64, u64)> {
        let rest = reason.strip_prefix("guild contrib ")?;
        let mut parts = rest.split(' ');
        let cycle = parts.next()?.parse::<u64>().ok()?;
        let serial = parts.next()?.strip_prefix('#')?.parse::<u64>().ok()?;
        let points = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some((cycle, serial, points))
    }

    /// Charges items from a player's bag as a guild contribution in one idempotent
    /// transaction. Repeating the same key returns the existing receipt without
    /// charging again.
    pub async fn contribute_later(
        &self,
        account: AccountId,
        guild_serial: u64,
        guild: &DefId,
        cycle: u64,
        (raw, count, worth): (u32, u32, u64),
        key: &str,
    ) -> ComfortResult<Contributed> {
        if !(1..=CAPACITY).contains(&count) {
            return Err(ComfortError::validation("count out of range"));
        }
        if matches!(raw, 18 | 32) {
            return Err(ComfortError::forbidden(
                "tools cannot be contributed to a guild",
            ));
        }
        market::sellable(&self.catalog, raw.into())?;
        let points = u64::from(count).saturating_mul(worth);
        let mut state = self.state.lock().await;
        Self::room(&state)?;
        let bag = self.open_bag(&mut state, account)?;
        let parsed_key = IdempotencyKey::parse(key)?;
        if let Some(receipt) = state.economy.receipt_for(&parsed_key) {
            let ticket = match (&state.batch, &state.flight) {
                (Some(_), _) => state.ticket,
                (None, Some(f)) => f.ticket,
                (None, None) => state.ticket.saturating_sub(1),
            };
            return Ok(Contributed {
                ticket,
                receipt: receipt.id.get(),
                cycle,
                guild_serial,
                guild: guild.clone(),
                account,
                item: raw,
                count,
                points,
            });
        }
        let what = item(raw.into());
        if state.economy.containers().get(bag)?.count(what) < u64::from(count) {
            return Err(ComfortError::conflict("not enough items in your bag"));
        }
        let cost = Bundle::default().item(what, count);
        let reason = Self::contrib_reason(cycle, guild_serial, points);
        let tx = TransactionBuilder::new(key, &reason)?.charge(account, bag, &cost);
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        let receipt = prepared
            .receipt()
            .ok_or_else(|| ComfortError::internal("contribution without receipt"))?
            .id
            .get();
        let ticket = self.absorb(&mut state, prepared)?;
        Ok(Contributed {
            ticket,
            receipt,
            cycle,
            guild_serial,
            guild: guild.clone(),
            account,
            item: raw,
            count,
            points,
        })
    }

    /// Contributions in the ledger after a receipt, oldest first.
    pub async fn contribution_receipts(&self, after: u64) -> Vec<ContribReceipt> {
        let state = self.state.lock().await;
        let mut out = Vec::new();
        for r in state.economy.all_receipts() {
            let Some((r_cycle, guild_serial, points)) = Self::parse_contrib_reason(&r.reason)
            else {
                continue;
            };
            if r.id.get() <= after {
                continue;
            }
            let account = r.entries.iter().find_map(|e| match e {
                Entry::Items {
                    from: Some(bag), ..
                } => state.economy.containers().get(*bag).ok()?.owner(),
                _ => None,
            });
            if let Some(account) = account {
                out.push(ContribReceipt {
                    receipt: r.id.get(),
                    cycle: r_cycle,
                    guild_serial,
                    account,
                    points,
                    at: r.at,
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{order, who, Dir};
    use super::*;

    #[tokio::test]
    async fn contribution_is_idempotent_and_recovers_after_crash() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let a = who(1);
        let gid = DefId::parse("reef")?;
        ledger.purchase(a, order(1, 10, 0, 1)).await?;

        let c = ledger
            .contribute_later(a, 7, &gid, 1, (2, 4, 10), "gcontrib:1:7:1:1")
            .await?;
        assert_eq!(c.points, 40);
        // Replaying the same key does not charge twice.
        let replay = ledger
            .contribute_later(a, 7, &gid, 1, (2, 4, 10), "gcontrib:1:7:1:1")
            .await?;
        assert_eq!(replay.receipt, c.receipt);
        // Tools and excess counts are refused.
        assert!(ledger
            .contribute_later(a, 7, &gid, 1, (18, 1, 10), "gcontrib:1:7:1:2")
            .await
            .is_err());
        assert!(ledger
            .contribute_later(a, 7, &gid, 1, (2, 20, 10), "gcontrib:1:7:1:3")
            .await
            .is_err());

        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);
        let ledger = dir.open().await;
        let bag = ledger.bag(a).await?.0;
        assert_eq!(bag.iter().find(|(i, _)| *i == 2).map(|(_, n)| *n), Some(6));
        let receipts = ledger.contribution_receipts(c.receipt - 1).await;
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0].guild_serial, 7);
        assert_eq!(receipts[0].account, a);
        assert_eq!(receipts[0].points, 40);
        assert!(ledger.contribution_receipts(c.receipt).await.is_empty());
        Ok(())
    }
}
