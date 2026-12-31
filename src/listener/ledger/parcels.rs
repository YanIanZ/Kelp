//! Goods in letters. They wait in containers that belong to whoever gets them, so nothing can
//! be lost if the letter itself is.
use super::*;
use crate::base::ContainerId;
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
fn read(c: &Container) -> Option<Parcel> {
    let item = c.stacks().next()?.item;
    Some(Parcel {
        container: c.id(),
        revision: c.revision(),
        item,
        count: u32::try_from(c.count(item)).ok()?,
    })
}

impl Ledger {
    /// Moves goods from a bag into a container for somebody else.
    pub async fn parcel_later(
        &self,
        from: AccountId,
        to: AccountId,
        (raw, count): (u32, u32),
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
        let key = format!("parcel:{}:{}", into.get(), state.economy.receipts());
        let tx = TransactionBuilder::new(&key, "parcel")?.move_items(bag, into, what, count);
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        let ticket = self.absorb(state, prepared)?;
        let parcel = read(state.economy.containers().get(into)?);
        Ok((ticket, parcel.ok_or_else(missing)?))
    }

    /// Everything that waits for a player.
    pub async fn parcels(&self, account: AccountId) -> Vec<Parcel> {
        let state = self.state.lock().await;
        let all = state.economy.containers();
        all.iter().filter(full(account)).filter_map(read).collect()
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
        let parcel = found.and_then(read).filter(same);
        let parcel = parcel.ok_or_else(gone)?;
        let held = all.get(bag)?;
        let fits = held.count(parcel.item) + u64::from(parcel.count) <= u64::from(CAPACITY);
        if !fits || !held.can_add(&self.catalog, &ItemStack::new(parcel.item, parcel.count)) {
            return Err(ComfortError::limit_exceeded(
                "You don't have room in your backpack!",
            ));
        }
        let key = format!("unpack:{}:{revision}", container.get());
        let tx = TransactionBuilder::new(&key, "parcel")?.move_items(
            container,
            bag,
            parcel.item,
            parcel.count,
        );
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
        let (_, one) = ledger.parcel_later(who(1), who(2), (2, 5)).await?;
        assert!(ledger.parcel_later(who(1), who(2), (2, 5)).await.is_err());
        assert!(ledger.parcel_later(who(1), who(1), (2, 1)).await.is_err());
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
        let (_, two) = ledger.parcel_later(who(1), who(2), (2, 3)).await?;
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
        let (_, first) = ledger.parcel_later(who(1), who(2), (2, 2)).await?;
        let full = ledger.unpack_later(who(2), first.container, first.revision);
        assert!(full.await.is_err());
        for _ in 1..MOST {
            ledger.parcel_later(who(1), who(2), (2, 1)).await?;
        }
        assert!(ledger.parcel_later(who(1), who(2), (2, 1)).await.is_err());
        assert_eq!(ledger.parcels(who(2)).await.len(), MOST);
        assert_eq!(dirt(&ledger, 1).await, 199 - 2 - (MOST as u16 - 1));
        Ok(())
    }
}
