//! Guild vault containers and atomic ledger transfers (R07.02).
//!
//! Every deposit and withdrawal executes as one idempotent ledger transaction,
//! producing a durable receipt ID keyed by the guild's never-reused serial ID.
//! Once confirmed, the vault container ID and bounded receipt log are persisted
//! in `Document<Groups>` so reads are O(1) and survive ledger receipt archiving,
//! while startup recovery reconciles any receipts committed right before a crash.
use super::market;
use super::*;
use crate::base::ContainerId;
use crate::social::{VaultEntry, MAX_VAULT_LOG};

/// Slots in a guild vault container.
pub(crate) const VAULT_SLOTS: usize = 20;

/// Result of a queued vault deposit or withdrawal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::listener) struct VaultMove {
    pub ticket: u64,
    pub guild_serial: u64,
    pub account: AccountId,
    pub container: ContainerId,
    pub receipt: u64,
    pub item: u32,
    pub count: u32,
    pub deposit: bool,
    pub at: u64,
}

impl Ledger {
    fn deposit_reason(guild_serial: u64) -> String {
        format!("guild vault deposit #{guild_serial}")
    }

    fn withdraw_reason(guild_serial: u64) -> String {
        format!("guild vault withdraw #{guild_serial}")
    }

    /// Fallback lookup of a guild's vault container from durable ledger receipts
    /// when `Group.vault` has not yet been persisted (e.g. crash recovery).
    fn find_vault(economy: &Economy, guild_serial: u64) -> Option<ContainerId> {
        let dep = Self::deposit_reason(guild_serial);
        let wit = Self::withdraw_reason(guild_serial);
        economy.all_receipts().iter().rev().find_map(|r| {
            if r.reason == dep {
                r.entries.iter().find_map(|e| match e {
                    Entry::Items { to: Some(c), .. } => Some(*c),
                    _ => None,
                })
            } else if r.reason == wit {
                r.entries.iter().find_map(|e| match e {
                    Entry::Items { from: Some(c), .. } => Some(*c),
                    _ => None,
                })
            } else {
                None
            }
        })
    }

    fn contents_of(economy: &Economy, container: ContainerId) -> Vec<(u32, u32)> {
        let Ok(c) = economy.containers().get(container) else {
            return Vec::new();
        };
        let mut totals: BTreeMap<u32, u32> = BTreeMap::new();
        for stack in c.stacks() {
            let raw = u32::try_from(stack.item.get()).unwrap_or(0);
            *totals.entry(raw).or_default() += stack.count;
        }
        totals.into_iter().collect()
    }

    /// Sorted `(item_id, total_count)` currently held in a guild's vault.
    /// Uses `hint` directly without scanning receipts when present, falling back
    /// to receipt lookup only if `hint` is `None`.
    pub async fn vault_contents_of(
        &self,
        guild_serial: u64,
        hint: Option<ContainerId>,
    ) -> Vec<(u32, u32)> {
        let state = self.state.lock().await;
        let Some(cid) = hint.or_else(|| Self::find_vault(&state.economy, guild_serial)) else {
            return Vec::new();
        };
        Self::contents_of(&state.economy, cid)
    }

    /// Recent vault receipts for `guild_serial` reconstructed from the ledger
    /// (oldest first, bounded by `MAX_VAULT_LOG`), used on startup to recover
    /// any moves committed right before a crash.
    pub async fn vault_receipts_of(&self, guild_serial: u64) -> Vec<(ContainerId, VaultEntry)> {
        let state = self.state.lock().await;
        let dep = Self::deposit_reason(guild_serial);
        let wit = Self::withdraw_reason(guild_serial);
        let mut out = Vec::new();
        for r in state.economy.all_receipts().iter().rev() {
            let deposit = if r.reason == dep {
                true
            } else if r.reason == wit {
                false
            } else {
                continue;
            };
            let found = r.entries.iter().find_map(|e| match e {
                Entry::Items {
                    from: Some(from),
                    to: Some(to),
                    item,
                    count,
                } => {
                    let (bag, container) = if deposit { (*from, *to) } else { (*to, *from) };
                    let actor = state.economy.containers().get(bag).ok()?.owner()?;
                    let raw = u32::try_from(item.get()).ok()?;
                    Some((
                        container,
                        VaultEntry {
                            receipt: r.id.get(),
                            actor,
                            deposit,
                            item: raw,
                            count: *count,
                            at: r.at,
                        },
                    ))
                }
                _ => None,
            });
            if let Some(entry) = found {
                out.push(entry);
                if out.len() >= MAX_VAULT_LOG {
                    break;
                }
            }
        }
        out.reverse();
        out
    }

    /// Moves items from a player's bag into a guild vault in one idempotent transaction.
    /// Creates the vault container lazily on first deposit, or reuses the guild's
    /// existing vault container.
    pub async fn vault_deposit_later(
        &self,
        account: AccountId,
        guild_serial: u64,
        existing: Option<ContainerId>,
        (raw, count): (u32, u32),
        key: &str,
    ) -> ComfortResult<VaultMove> {
        if !(1..=CAPACITY).contains(&count) {
            return Err(ComfortError::validation("count out of range"));
        }
        if matches!(raw, 18 | 32) {
            return Err(ComfortError::forbidden(
                "tools cannot be placed in the vault",
            ));
        }
        market::sellable(&self.catalog, raw.into())?;
        let mut state = self.state.lock().await;
        Self::room(&state)?;
        let bag = self.open_bag(&mut state, account)?;
        let parsed_key = IdempotencyKey::parse(key)?;
        if let Some(receipt) = state.economy.receipt_for(&parsed_key) {
            let to_container = receipt.entries.iter().find_map(|e| match e {
                Entry::Items { to: Some(c), .. } => Some(*c),
                _ => None,
            });
            let container = to_container
                .or(existing)
                .or_else(|| Self::find_vault(&state.economy, guild_serial))
                .ok_or_else(|| ComfortError::conflict("transaction key was already used"))?;
            let ticket = match (&state.batch, &state.flight) {
                (Some(_), _) => state.ticket,
                (None, Some(f)) => f.ticket,
                (None, None) => state.ticket.saturating_sub(1),
            };
            return Ok(VaultMove {
                ticket,
                guild_serial,
                account,
                container,
                receipt: receipt.id.get(),
                item: raw,
                count,
                deposit: true,
                at: receipt.at,
            });
        }
        let what = item(raw.into());
        if state.economy.containers().get(bag)?.count(what) < u64::from(count) {
            return Err(ComfortError::conflict("not enough items in your bag"));
        }
        let container = match existing.or_else(|| Self::find_vault(&state.economy, guild_serial)) {
            Some(cid) => {
                let c = state.economy.containers().get(cid)?;
                if c.kind() != ContainerKind::Storage {
                    return Err(ComfortError::validation("not a guild vault"));
                }
                cid
            }
            None => {
                let (cid, prepared) = state.economy.prepare_container(|id| {
                    Container::new(id, ContainerKind::Storage, VAULT_SLOTS)
                })?;
                self.absorb(&mut state, prepared)?;
                cid
            }
        };
        let reason = Self::deposit_reason(guild_serial);
        let at = now_ms();
        let tx = TransactionBuilder::new(key, &reason)?.move_items(bag, container, what, count);
        let prepared = state.economy.prepare(&self.catalog, tx, at)?;
        let receipt = prepared
            .receipt()
            .ok_or_else(|| ComfortError::internal("vault transaction without receipt"))?
            .id
            .get();
        let ticket = self.absorb(&mut state, prepared)?;
        Ok(VaultMove {
            ticket,
            guild_serial,
            account,
            container,
            receipt,
            item: raw,
            count,
            deposit: true,
            at,
        })
    }

    /// Moves items from a guild vault into a player's bag in one idempotent transaction.
    pub async fn vault_withdraw_later(
        &self,
        account: AccountId,
        guild_serial: u64,
        existing: Option<ContainerId>,
        (raw, count): (u32, u32),
        key: &str,
    ) -> ComfortResult<VaultMove> {
        if !(1..=CAPACITY).contains(&count) {
            return Err(ComfortError::validation("count out of range"));
        }
        if matches!(raw, 18 | 32) {
            return Err(ComfortError::forbidden(
                "tools cannot be withdrawn from the vault",
            ));
        }
        market::sellable(&self.catalog, raw.into())?;
        let mut state = self.state.lock().await;
        Self::room(&state)?;
        let bag = self.open_bag(&mut state, account)?;
        let parsed_key = IdempotencyKey::parse(key)?;
        let container = existing
            .or_else(|| Self::find_vault(&state.economy, guild_serial))
            .ok_or_else(|| ComfortError::not_found("the guild vault is empty"))?;
        if let Some(receipt) = state.economy.receipt_for(&parsed_key) {
            let ticket = match (&state.batch, &state.flight) {
                (Some(_), _) => state.ticket,
                (None, Some(f)) => f.ticket,
                (None, None) => state.ticket.saturating_sub(1),
            };
            return Ok(VaultMove {
                ticket,
                guild_serial,
                account,
                container,
                receipt: receipt.id.get(),
                item: raw,
                count,
                deposit: false,
                at: receipt.at,
            });
        }
        let what = item(raw.into());
        let vault = state.economy.containers().get(container)?;
        if vault.kind() != ContainerKind::Storage {
            return Err(ComfortError::validation("not a guild vault"));
        }
        if vault.count(what) < u64::from(count) {
            return Err(ComfortError::conflict("not enough items in the vault"));
        }
        let held = state.economy.containers().get(bag)?.count(what);
        if held + u64::from(count) > u64::from(CAPACITY) {
            return Err(ComfortError::limit_exceeded(
                "your bag cannot hold that many",
            ));
        }
        let reason = Self::withdraw_reason(guild_serial);
        let at = now_ms();
        let tx = TransactionBuilder::new(key, &reason)?.move_items(container, bag, what, count);
        let prepared = state.economy.prepare(&self.catalog, tx, at)?;
        let receipt = prepared
            .receipt()
            .ok_or_else(|| ComfortError::internal("vault transaction without receipt"))?
            .id
            .get();
        let ticket = self.absorb(&mut state, prepared)?;
        Ok(VaultMove {
            ticket,
            guild_serial,
            account,
            container,
            receipt,
            item: raw,
            count,
            deposit: false,
            at,
        })
    }

    #[cfg(test)]
    pub(in crate::listener) async fn archive_receipts(&self, keep: usize) {
        let mut state = self.state.lock().await;
        let _ = state
            .economy
            .archive(keep, &crate::economy::ReceiptPins::none());
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{order, who, Dir};
    use super::*;

    #[tokio::test]
    async fn vault_deposit_withdraw_idempotent_and_crash_safe() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let (a, b) = (who(1), who(2));
        let serial = 1;
        ledger.purchase(a, order(1, 10, 0, 1)).await?;
        ledger.bag(b).await?;

        let dep = ledger
            .vault_deposit_later(a, serial, None, (2, 6), "vault:1:dep:1")
            .await?;
        assert!(dep.deposit && dep.receipt > 0);
        // Repeating the same idempotency key returns the same receipt and does not double-move.
        let replay = ledger
            .vault_deposit_later(a, serial, None, (2, 6), "vault:1:dep:1")
            .await?;
        assert_eq!(replay.receipt, dep.receipt);
        assert_eq!(replay.container, dep.container);
        assert_eq!(ledger.vault_contents_of(serial, None).await, vec![(2, 6)]);

        // A second deposit without a hint reuses the same vault container.
        let dep2 = ledger
            .vault_deposit_later(a, serial, None, (2, 2), "vault:1:dep:2")
            .await?;
        assert_eq!(dep2.container, dep.container);
        assert_eq!(ledger.vault_contents_of(serial, None).await, vec![(2, 8)]);

        let wit = ledger
            .vault_withdraw_later(b, serial, None, (2, 4), "vault:1:wit:1")
            .await?;
        assert!(!wit.deposit && wit.receipt > dep2.receipt);
        // Repeating withdrawal key does not withdraw twice.
        let replay_wit = ledger
            .vault_withdraw_later(b, serial, None, (2, 4), "vault:1:wit:1")
            .await?;
        assert_eq!(replay_wit.receipt, wit.receipt);

        assert!(ledger.store_edits().await.is_empty());
        // Simulate crash: drop without close and reopen.
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!(ledger.vault_contents_of(serial, None).await, vec![(2, 4)]);
        let log = ledger.vault_receipts_of(serial).await;
        assert_eq!(log.len(), 3);
        assert_eq!(log[0].1.actor, a);
        assert!(log[0].1.deposit);
        assert_eq!(log[2].1.actor, b);
        assert!(!log[2].1.deposit);
        // A different guild serial sees neither the container nor the log.
        assert!(ledger.vault_contents_of(2, None).await.is_empty());
        assert!(ledger.vault_receipts_of(2).await.is_empty());
        let bag_a = ledger.bag(a).await?.0;
        let bag_b = ledger.bag(b).await?.0;
        assert_eq!(
            bag_a.iter().find(|(i, _)| *i == 2).map(|(_, n)| *n),
            Some(2)
        );
        assert_eq!(
            bag_b.iter().find(|(i, _)| *i == 2).map(|(_, n)| *n),
            Some(4)
        );
        Ok(())
    }

    #[tokio::test]
    async fn vault_rejects_tools_missing_items_and_bag_overflow() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let (a, b) = (who(1), who(2));
        let serial = 2;
        ledger.purchase(a, order(1, 5, 0, 1)).await?;
        ledger.purchase(b, order(2, 198, 0, 1)).await?;

        // Tools cannot be deposited.
        assert!(ledger
            .vault_deposit_later(a, serial, None, (18, 1), "vault:2:tool:1")
            .await
            .is_err());
        assert!(ledger
            .vault_deposit_later(a, serial, None, (32, 1), "vault:2:tool:2")
            .await
            .is_err());
        // Cannot deposit more than held.
        assert!(ledger
            .vault_deposit_later(a, serial, None, (2, 10), "vault:2:over:1")
            .await
            .is_err());

        let dep = ledger
            .vault_deposit_later(a, serial, None, (2, 5), "vault:2:ok:1")
            .await?;
        // Cannot withdraw more than in vault.
        assert!(ledger
            .vault_withdraw_later(b, serial, Some(dep.container), (2, 6), "vault:2:over:2")
            .await
            .is_err());
        // Cannot overflow player bag (b has 198, capacity 200).
        assert!(ledger
            .vault_withdraw_later(b, serial, Some(dep.container), (2, 3), "vault:2:over:3")
            .await
            .is_err());
        // Exact fit (2) succeeds.
        ledger
            .vault_withdraw_later(b, serial, Some(dep.container), (2, 2), "vault:2:ok:2")
            .await?;
        assert!(ledger.store_edits().await.is_empty());
        assert_eq!(
            ledger.vault_contents_of(serial, Some(dep.container)).await,
            vec![(2, 3)]
        );
        Ok(())
    }
}
