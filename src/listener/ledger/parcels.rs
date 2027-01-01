//! Goods in letters. They wait in containers that belong to whoever gets them, so nothing can
//! be lost if the letter itself is.
use super::*;
use crate::base::{ContainerId, TransactionId};
use crate::social::Parcel;

/// Parcels that may wait for one player.
pub(in crate::listener) const MOST: usize = 20;
/// Kinds of stacks in one container. A parcel has one item, which may need more than a stack.
const PLACES: usize = 4;

fn full(account: AccountId) -> impl Fn(&&Container) -> bool {
    move |c| {
        let waits = c.kind() == ContainerKind::Mail && c.stacks().next().is_some();
        waits && c.owner() == Some(account)
    }
}
/// Who holds the gems of a parcel. Containers hold one parcel at a time and their numbers are
/// never used again, so the number alone names the balance, without any receipt. The highest bit
/// keeps them apart from the numbers of transactions, which name the escrows of auctions.
fn purse_of(container: ContainerId) -> ComfortResult<Holder> {
    let id = TransactionId::new(1 << 63 | container.get()).ok_or_else(missing)?;
    Ok(Holder::Escrow(id))
}
fn read(economy: &Economy, c: &Container) -> Option<Parcel> {
    let item = c.stacks().next()?.item;
    Some(Parcel {
        container: c.id(),
        revision: c.revision(),
        item,
        count: u32::try_from(c.count(item)).ok()?,
        gems: economy.wallets().balance(purse_of(c.id()).ok()?, &credit()),
    })
}

impl Ledger {
    /// Moves goods from a bag into a container for somebody else, with gems sent along. The
    /// gems leave the sender's purse in the same entry, so the goods and the gems are stored
    /// or both are not.
    pub async fn parcel_with_gems(
        &self,
        from: AccountId,
        to: AccountId,
        (raw, count): (u32, u32),
        gems: u64,
    ) -> ComfortResult<(u64, Parcel)> {
        self.market()?;
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let what = market::sellable(&self.catalog, raw.into())?;
        if from == to || matches!(raw, 18 | 32) || !(1..=CAPACITY).contains(&count) {
            return Err(ComfortError::validation("You cannot send that."));
        }
        let bag = self.open_bag(state, from)?;
        let purse = state.economy.balance(from, &credit());
        if purse < gems {
            return Err(ComfortError::conflict("You don't have that many gems."));
        }
        let all = state.economy.containers();
        if !all.get(bag)?.contains(what, count) {
            return Err(ComfortError::conflict("You don't have that many."));
        }
        if all.iter().filter(full(to)).count() >= MOST {
            return Err(ComfortError::limit_exceeded(
                "Too many parcels wait for this player.",
            ));
        }
        let empty = |c: &&Container| c.kind() == ContainerKind::Mail && c.stacks().next().is_none();
        let free = all.owned_by(to).find(empty).map(Container::id);
        let into = match free {
            Some(container) => container,
            None => {
                let (container, prepared) = state.economy.prepare_container(|id| {
                    Ok(Container::new(id, ContainerKind::Mail, PLACES)?.owned_by(to))
                })?;
                self.absorb(state, prepared)?;
                container
            }
        };
        // Receipts are never counted down, so the same parcel can be sent again.
        let key = format!("parcel:{}:{}", into.get(), state.economy.receipts());
        let mut tx = TransactionBuilder::new(&key, "parcel")?.move_items(bag, into, what, count);
        if gems != 0 {
            let waits = purse_of(into)?;
            tx = tx.money(Some(Holder::Account(from)), Some(waits), &credit(), gems);
        }
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        let ticket = self.absorb(state, prepared)?;
        let economy = &state.economy;
        let parcel = read(economy, economy.containers().get(into)?);
        Ok((ticket, parcel.ok_or_else(missing)?))
    }

    /// Everything that waits for a player, with the gems that came with each one.
    pub async fn parcels(&self, account: AccountId) -> Vec<Parcel> {
        let state = self.state.lock().await;
        let all = state.economy.containers();
        all.iter()
            .filter(full(account))
            .filter_map(|c| read(&state.economy, c))
            .collect()
    }

    /// Gems for somebody else, without goods. The gems leave the sender and arrive at the
    /// receiver in one entry, so the letter is only a note of what was stored.
    pub async fn gems_later(
        &self,
        from: AccountId,
        to: AccountId,
        gems: u64,
    ) -> ComfortResult<u64> {
        self.market()?;
        if gems == 0 || from == to {
            return Err(ComfortError::validation("You cannot send that."));
        }
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        self.open_bag(state, from)?;
        self.open_bag(state, to)?;
        let purse = state.economy.balance(from, &credit());
        if purse < gems {
            return Err(ComfortError::conflict("You don't have that many gems."));
        }
        if state.economy.balance(to, &credit()) + gems > MOST_GEMS {
            return Err(ComfortError::limit_exceeded("Those gems cannot be held."));
        }
        // The receipt numbers grow, so this entry can be found later, and a second gift of
        // the same size is not taken for the first one.
        let key = format!("gift:{}:{}", state.economy.receipts(), gems);
        let tx = TransactionBuilder::new(&key, "gift")?.pay(from, to, &credit(), gems);
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        self.absorb(state, prepared)
    }

    /// Moves a whole parcel into the bag, if it still is the one that was shown.
    pub async fn unpack_later(
        &self,
        account: AccountId,
        container: ContainerId,
        revision: u64,
    ) -> ComfortResult<(u64, Parcel)> {
        let gone = || ComfortError::conflict("You have taken that already.");
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let all = state.economy.containers();
        let same = |p: &Parcel| p.container == container && p.revision == revision;
        let found = all.get(container).ok().filter(|c| full(account)(c));
        let parcel = found.and_then(|c| read(&state.economy, c)).filter(same);
        let parcel = parcel.ok_or_else(gone)?;
        let held = all.get(bag)?;
        let fits = held.count(parcel.item) + u64::from(parcel.count) <= u64::from(CAPACITY);
        if !fits || !held.can_add(&self.catalog, &ItemStack::new(parcel.item, parcel.count)) {
            return Err(ComfortError::limit_exceeded(
                "You don't have room in your backpack!",
            ));
        }
        let purse = state.economy.balance(account, &credit());
        if parcel.gems != 0 && purse + parcel.gems > MOST_GEMS {
            return Err(ComfortError::limit_exceeded("You cannot hold more gems."));
        }
        let key = format!("unpack:{}:{revision}", container.get());
        let mut tx = TransactionBuilder::new(&key, "parcel")?.move_items(
            container,
            bag,
            parcel.item,
            parcel.count,
        );
        if parcel.gems != 0 {
            let waited = purse_of(container)?;
            let to = Holder::Account(account);
            tx = tx.money(Some(waited), Some(to), &credit(), parcel.gems);
        }
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        Ok((self.absorb(state, prepared)?, parcel))
    }
}
fn missing() -> ComfortError {
    ComfortError::internal("parcel")
}

#[cfg(test)]
mod tests {
    use super::super::tests::{order, who, Dir};
    use super::*;

    async fn dirt(ledger: &Ledger, n: u64) -> u16 {
        let bag = ledger.bag(who(n)).await.unwrap().0;
        bag.iter().find(|(raw, _)| *raw == 2).map_or(0, |b| b.1)
    }

    async fn take(ledger: &Ledger, n: u64, p: Parcel) -> ComfortResult<(u64, Parcel)> {
        ledger.unpack_later(who(n), p.container, p.revision).await
    }

    #[tokio::test]
    async fn parcels_survive_a_crash_and_are_taken_once_by_their_owner() -> ComfortResult<()> {
        let dir = Dir::new();
        let open = || {
            dir.open_with(Options {
                market: true,
                ..Options::default()
            })
        };
        let ledger = open().await;
        ledger.purchase(who(1), order(1, 9, 0, 1)).await?;
        let (_, one) = ledger.parcel_with_gems(who(1), who(2), (2, 5), 0).await?;
        assert!(ledger
            .parcel_with_gems(who(1), who(2), (2, 5), 0)
            .await
            .is_err());
        assert!(ledger
            .parcel_with_gems(who(1), who(1), (2, 1), 0)
            .await
            .is_err());
        ledger.store_edits().await;
        drop(ledger);
        // Killed before anybody wrote a letter about it.
        let ledger = open().await;
        assert_eq!(ledger.parcels(who(2)).await, [one]);
        assert!(
            take(&ledger, 1, one).await.is_err(),
            "not the sender's any more"
        );
        take(&ledger, 2, one).await?;
        assert!(take(&ledger, 2, one).await.is_err(), "twice in one batch");
        ledger.store_edits().await;
        drop(ledger);
        // Killed before the letter was told that the goods are gone.
        let ledger = open().await;
        assert!(take(&ledger, 2, one).await.is_err());
        assert_eq!((dirt(&ledger, 1).await, dirt(&ledger, 2).await), (4, 5));
        // The next parcel uses the same container, and an old letter does not open it.
        let (_, two) = ledger.parcel_with_gems(who(1), who(2), (2, 3), 0).await?;
        assert_eq!(two.container, one.container);
        assert!(take(&ledger, 2, one).await.is_err());
        take(&ledger, 2, two).await?;
        assert_eq!((dirt(&ledger, 1).await, dirt(&ledger, 2).await), (1, 8));
        Ok(())
    }

    #[tokio::test]
    async fn parcels_are_bounded_and_wait_for_room() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir
            .open_with(Options {
                market: true,
                ..Options::default()
            })
            .await;
        ledger.purchase(who(1), order(1, 199, 0, 1)).await?;
        ledger.purchase(who(2), order(2, 199, 0, 1)).await?;
        let (_, first) = ledger.parcel_with_gems(who(1), who(2), (2, 2), 0).await?;
        let full = ledger.unpack_later(who(2), first.container, first.revision);
        assert!(full.await.is_err());
        for _ in 1..MOST {
            ledger.parcel_with_gems(who(1), who(2), (2, 1), 0).await?;
        }
        assert!(ledger
            .parcel_with_gems(who(1), who(2), (2, 1), 0)
            .await
            .is_err());
        assert_eq!(ledger.parcels(who(2)).await.len(), MOST);
        assert_eq!(dirt(&ledger, 1).await, 199 - 2 - (MOST as u16 - 1));
        Ok(())
    }

    #[tokio::test]
    async fn gems_travel_with_a_parcel_and_are_taken_once() -> ComfortResult<()> {
        let dir = Dir::new();
        let open = || {
            dir.open_with(Options {
                market: true,
                ..Options::default()
            })
        };
        let ledger = open().await;
        ledger.purchase(who(1), order(1, 9, 0, 1)).await?;
        let (_, one) = ledger.parcel_with_gems(who(1), who(2), (2, 5), 30).await?;
        assert_eq!((one.gems, ledger.bag(who(1)).await?.1), (30, 69));
        assert!(
            ledger
                .parcel_with_gems(who(1), who(2), (2, 1), 500)
                .await
                .is_err(),
            "the purse has to hold the gems"
        );
        assert_eq!(ledger.bag(who(1)).await?.1, 69, "a failed one pays nothing");
        ledger.store_edits().await;
        drop(ledger);
        // Killed before anyone wrote a letter about it, and the gems came along.
        let ledger = open().await;
        let waiting = ledger.parcels(who(2)).await;
        assert_eq!(waiting, [one]);
        assert_eq!(waiting[0].gems, 30);
        let (_, taken) = take(&ledger, 2, one).await?;
        assert_eq!(taken.gems, 30);
        assert_eq!(ledger.bag(who(2)).await?.1, 130);
        assert!(take(&ledger, 2, one).await.is_err(), "twice in one batch");
        ledger.store_edits().await;
        drop(ledger);
        let ledger = open().await;
        assert!(take(&ledger, 2, one).await.is_err());
        assert_eq!(ledger.bag(who(2)).await?.1, 130);
        Ok(())
    }

    #[tokio::test]
    async fn a_parcel_that_waits_is_taken_once_after_a_restart() -> ComfortResult<()> {
        let dir = Dir::new();
        let open = || {
            dir.open_with(Options {
                market: true,
                ..Options::default()
            })
        };
        let ledger = open().await;
        ledger.purchase(who(1), order(1, 9, 0, 1)).await?;
        let (_, one) = ledger.parcel_with_gems(who(1), who(2), (2, 5), 25).await?;
        assert_eq!(ledger.parcels(who(2)).await, [one]);
        ledger.store_edits().await;
        drop(ledger);
        let ledger = open().await;
        // The letter and the container are both gone from memory, and the purse says how much
        // came with the goods.
        let waiting = ledger.parcels(who(2)).await;
        assert_eq!(waiting, [one]);
        assert_eq!(waiting[0].gems, 25);
        take(&ledger, 2, one).await?;
        assert_eq!(ledger.bag(who(2)).await?.1, 125);
        assert!(take(&ledger, 2, one).await.is_err());
        // The container is free again, so the next parcel of it is a new one, and the gems
        // that came with it are paid when it is taken.
        ledger.purchase(who(1), order(1, 9, 0, 1)).await?;
        let (_, two) = ledger.parcel_with_gems(who(1), who(2), (2, 1), 5).await?;
        assert_eq!(two.gems, 5, "the second parcel names its own gems");
        take(&ledger, 2, two).await?;
        assert_eq!(
            (dirt(&ledger, 2).await, ledger.bag(who(2)).await?.1),
            (6, 130)
        );
        Ok(())
    }

    #[tokio::test]
    async fn gems_without_goods_are_paid_once_and_survive_a_crash() -> ComfortResult<()> {
        let dir = Dir::new();
        let open = || {
            dir.open_with(Options {
                market: true,
                ..Options::default()
            })
        };
        let ledger = open().await;
        assert!(ledger.gems_later(who(1), who(2), 0).await.is_err());
        assert!(ledger.gems_later(who(1), who(1), 5).await.is_err());
        assert!(ledger.gems_later(who(1), who(2), 101).await.is_err());
        ledger.gems_later(who(1), who(2), 40).await?;
        assert_eq!(
            (ledger.bag(who(1)).await?.1, ledger.bag(who(2)).await?.1),
            (60, 140)
        );
        ledger.store_edits().await;
        drop(ledger);
        let ledger = open().await;
        assert_eq!(
            (ledger.bag(who(1)).await?.1, ledger.bag(who(2)).await?.1),
            (60, 140)
        );
        Ok(())
    }

    /// Every gem that exists, wherever it is.
    async fn issued(ledger: &Ledger) -> u64 {
        let state = ledger.state.lock().await;
        let wallets = state.economy.wallets();
        assert!(wallets.reconcile().is_empty());
        wallets.issued(&credit())
    }

    #[tokio::test]
    async fn the_same_parcel_can_be_sent_again() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir
            .open_with(Options {
                market: true,
                ..Options::default()
            })
            .await;
        ledger.purchase(who(1), order(1, 8, 0, 1)).await?;
        // The second round sends gems, and the purse is the same each time.
        for (gems, wanted) in [(0, [2, 4]), (5, [6, 8])] {
            for dirt_now in wanted {
                let (_, p) = ledger
                    .parcel_with_gems(who(1), who(2), (2, 2), gems)
                    .await?;
                assert_eq!((p.count, p.gems), (2, gems));
                take(&ledger, 2, p).await?;
                assert_eq!(dirt(&ledger, 2).await, dirt_now);
                if gems > 0 {
                    ledger.gems_later(who(2), who(1), gems).await?;
                }
            }
        }
        assert_eq!(dirt(&ledger, 1).await, 0);
        Ok(())
    }

    #[tokio::test]
    async fn gems_that_wait_outlast_their_receipt() -> ComfortResult<()> {
        let dir = Dir::new();
        let open = || {
            dir.open_with(Options {
                market: true,
                ..Options::default()
            })
        };
        let ledger = open().await;
        ledger.purchase(who(1), order(1, 9, 0, 1)).await?;
        ledger.bag(who(2)).await?;
        let all = issued(&ledger).await;
        let (_, sent) = ledger.parcel_with_gems(who(1), who(2), (2, 5), 30).await?;
        assert_eq!(issued(&ledger).await, all, "waiting gems still exist");
        ledger.store_edits().await;
        drop(ledger);
        let ledger = open().await;
        ledger.archive_receipts(0).await;
        assert_eq!(ledger.parcels(who(2)).await, [sent]);
        take(&ledger, 2, sent).await?;
        assert_eq!(ledger.bag(who(2)).await?.1, 130);
        assert_eq!(issued(&ledger).await, all);
        // The container is used again, and nothing is left over from before.
        let (_, next) = ledger.parcel_with_gems(who(1), who(2), (2, 1), 0).await?;
        assert_eq!((next.container, next.gems), (sent.container, 0));
        Ok(())
    }
}
