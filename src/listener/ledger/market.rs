//! Auctions, offers and trades on the live ledger. Selected with
//! `KELP_QA_MARKET=toolkit`, which also makes test credits transferable.
use super::*;
use crate::base::ContainerId;
use crate::gameplay::{Auction, AuctionStep, AuctionTerms, Fee, Offer, Trade};
use std::collections::BTreeSet;

const TICK_MS: u64 = 1_000;
const MAX_LISTED: usize = 64;
const MAX_PER_ACCOUNT: usize = 2;

/// Something that happened to an account without a request of its own.
#[derive(Debug, PartialEq)]
pub(in crate::listener) struct Notice {
    pub account: AccountId,
    pub text: String,
}

fn label(item: ItemId) -> &'static str {
    match item.get() {
        2 => "Dirt",
        10 => "Rock",
        _ => "item",
    }
}
/// A running auction as one player sees it.
pub(in crate::listener) struct Auctioned {
    pub id: String,
    pub item: ItemId,
    pub count: u32,
    pub next_bid: u64,
    pub left_ms: u64,
    pub yours: bool,
    pub leading: bool,
    pub bids: bool,
}
impl Auctioned {
    pub fn line(&self) -> String {
        let mine = match (self.leading, self.yours) {
            (true, _) => ", you lead",
            (_, true) => ", yours",
            _ => "",
        };
        format!(
            "{}: {} {}, next bid {}, {} left{mine}",
            self.id,
            self.count,
            label(self.item),
            self.next_bid,
            crate::text::format::duration(self.left_ms),
        )
    }
}
/// Packs at a fixed price as one player sees them.
pub(in crate::listener) struct Offered {
    pub id: String,
    /// Changes with the price. A purchase names the version it was shown.
    pub version: u32,
    pub item: ItemId,
    pub count: u32,
    pub price: u64,
    pub packs: u64,
    pub yours: bool,
}
impl Offered {
    pub fn line(&self) -> String {
        format!(
            "{} v{}: {} {} for {} credits, {} in stock{}",
            self.id,
            self.version,
            self.count,
            label(self.item),
            self.price,
            self.packs,
            if self.yours { ", yours" } else { "" },
        )
    }
}
fn sellable(raw: u64) -> ComfortResult<ItemId> {
    match raw {
        2 | 10 => Ok(item(raw)),
        _ => Err(ComfortError::validation("this item cannot be sold")),
    }
}
fn ready(state: &State) -> ComfortResult<()> {
    match state.failed {
        true => Err(ComfortError::storage("ledger needs a restart")),
        false => Ok(()),
    }
}

impl Ledger {
    fn market(&self) -> ComfortResult<()> {
        match self.options.market {
            true => Ok(()),
            false => Err(ComfortError::conflict("the market is off")),
        }
    }

    /// Reads everything about value again after a write with an unknown result.
    pub(super) async fn resync(&self, state: &mut State) -> ComfortResult<()> {
        let read = async {
            let economy = self.recover().await?.economy;
            let auctions = self.repo().load_auctions(&economy).await?;
            let offers = self.repo().load_offers().await?;
            Ok::<_, ComfortError>((economy, auctions, offers))
        };
        match read.await {
            Ok((economy, auctions, offers)) => {
                state.economy = economy;
                state.auctions = auctions
                    .into_iter()
                    .map(|a| (a.id().to_owned(), a))
                    .collect();
                (state.offers, state.offers_version) = offers;
                Ok(())
            }
            Err(error) => {
                state.failed = true;
                Err(error)
            }
        }
    }

    /// Containers that belong to something on sale.
    fn referenced(state: &State) -> BTreeSet<ContainerId> {
        let auctions = state.auctions.values().filter(|a| !a.is_settled());
        auctions
            .map(|a| a.terms().stock)
            .chain(state.offers.values().map(|o| o.stock))
            .collect()
    }
    /// Empty container for goods of an account, reused if there is one.
    async fn stock_for(&self, state: &mut State, account: AccountId) -> ComfortResult<ContainerId> {
        let used = Self::referenced(state);
        let free = state
            .economy
            .containers()
            .owned_by(account)
            .find(|c| {
                c.kind() == ContainerKind::Escrow
                    && !used.contains(&c.id())
                    && c.stacks().next().is_none()
            })
            .map(Container::id);
        if let Some(id) = free {
            return Ok(id);
        }
        let (id, prepared) = state.economy.prepare_container(|id| {
            Ok(Container::new(id, ContainerKind::Escrow, 4)?.owned_by(account))
        })?;
        self.commit(state, prepared).await?;
        Ok(id)
    }

    /// Live bags hold at most [`CAPACITY`] of a kind, also in several stacks.
    pub(super) fn check_bags(prepared: &Prepared) -> ComfortResult<()> {
        for bag in prepared.containers() {
            if bag.kind() == ContainerKind::Backpack
                && contents(bag)?.iter().any(|(_, n)| u32::from(*n) > CAPACITY)
            {
                return Err(ComfortError::limit_exceeded("not enough room in a bag"));
            }
        }
        Ok(())
    }
    async fn transact(&self, state: &mut State, tx: TransactionBuilder) -> ComfortResult<()> {
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        Self::check_bags(&prepared)?;
        self.commit(state, prepared).await
    }

    /// Moves goods into a separate container, where they cannot be used.
    async fn deposit(
        &self,
        state: &mut State,
        account: AccountId,
        kind: ItemId,
        count: u32,
    ) -> ComfortResult<ContainerId> {
        let bag = self.bag_of(state, account).await?;
        if state.economy.containers().get(bag)?.count(kind) < u64::from(count) {
            return Err(ComfortError::conflict("you do not have that many"));
        }
        let stock = self.stock_for(state, account).await?;
        let key = format!("stock:{}:{}", stock.get(), state.economy.revision());
        let tx = TransactionBuilder::new(&key, "goods for sale")?;
        self.transact(state, tx.move_items(bag, stock, kind, count))
            .await?;
        Ok(stock)
    }

    /// Returns goods that are not on sale to the bag, as far as they fit. Covers
    /// a crash between setting goods aside and listing them, and deliveries that
    /// waited for room.
    pub(super) async fn collect(&self, state: &mut State, account: AccountId) -> ComfortResult<()> {
        let used = Self::referenced(state);
        let waiting: Vec<_> = state
            .economy
            .containers()
            .owned_by(account)
            .filter(|c| c.kind() == ContainerKind::Escrow && !used.contains(&c.id()))
            .flat_map(|c| c.stacks().map(|s| (c.id(), s.item, s.count)))
            .collect();
        for (from, kind, count) in waiting {
            let bag = self.bag_of(state, account).await?;
            let held = state.economy.containers().get(bag)?.count(kind);
            let room = u64::from(CAPACITY).saturating_sub(held) as u32;
            let n = count.min(room);
            if n == 0 {
                continue;
            }
            let key = format!("return:{}:{}", from.get(), state.economy.revision());
            let tx = TransactionBuilder::new(&key, "goods returned")?;
            self.transact(state, tx.move_items(from, bag, kind, n))
                .await?;
        }
        Ok(())
    }
    /// Accounts with goods that wait for room in a bag or were orphaned.
    pub(super) fn waiting(state: &State) -> BTreeSet<AccountId> {
        let used = Self::referenced(state);
        state
            .economy
            .containers()
            .iter()
            .filter(|c| {
                c.kind() == ContainerKind::Escrow
                    && !used.contains(&c.id())
                    && c.stacks().next().is_some()
            })
            .filter_map(Container::owner)
            .collect()
    }

    /// Stores and commits a step. An unknown result is looked up, never guessed.
    async fn advance(
        &self,
        state: &mut State,
        id: &str,
        step: AuctionStep,
        now: u64,
    ) -> ComfortResult<()> {
        let key = step.key().clone();
        let auction = state.auctions.get_mut(id).ok_or_else(gone)?;
        let repo = self.repo();
        let Err(error) = repo
            .commit_auction(&mut state.economy, &self.catalog, auction, step, now)
            .await
        else {
            return Ok(());
        };
        if !auction.is_pending() {
            return Err(error);
        }
        self.resync(state).await?;
        match state.economy.is_used(&key) {
            true => Ok(()),
            false => Err(error),
        }
    }
    /// Drops the record of an ended auction. Until that works it stays settled.
    async fn forget(&self, state: &mut State, id: &str) {
        if let Some(a) = state.auctions.get(id).filter(|a| a.is_settled()) {
            if self.repo().delete_auction(a).await.is_ok() {
                state.auctions.remove(id);
            }
        }
    }

    pub async fn auction_open(
        &self,
        seller: AccountId,
        (kind, count): (u64, u32),
        minimum: u64,
        duration_ms: u64,
    ) -> ComfortResult<String> {
        self.market()?;
        let kind = sellable(kind)?;
        let mut guard = self.settled().await;
        let state = &mut *guard;
        ready(state)?;
        let running = || state.auctions.values().filter(|a| !a.is_settled());
        if running().count() >= MAX_LISTED
            || running().filter(|a| a.terms().seller == seller).count() >= MAX_PER_ACCOUNT
        {
            return Err(ComfortError::limit_exceeded("too many running auctions"));
        }
        let stock = self.deposit(state, seller, kind, count).await?;
        let now = now_ms();
        // Revisions never repeat, so neither do these IDs.
        let id = state.economy.revision().to_string();
        let terms = AuctionTerms {
            seller,
            return_to: self.bag_of(state, seller).await?,
            stock,
            item: kind,
            count,
            currency: credit(),
            minimum,
            step: (minimum / 20).max(1),
            ends_at: now.saturating_add(duration_ms),
            fee: Fee::default(),
        };
        let opened = match Auction::open(&id, terms, &state.economy, now) {
            Ok(auction) => self.repo().create_auction(auction).await,
            Err(error) => Err(error),
        };
        match opened {
            Ok(auction) => {
                state.auctions.insert(id.clone(), auction);
                Ok(id)
            }
            Err(error) => {
                self.resync(state).await?;
                if state.auctions.contains_key(&id) {
                    return Ok(id);
                }
                self.collect(state, seller).await?;
                Err(error)
            }
        }
    }

    /// Returns who was outbid.
    pub async fn auction_bid(
        &self,
        by: AccountId,
        id: &str,
        amount: u64,
    ) -> ComfortResult<Option<AccountId>> {
        self.market()?;
        let mut guard = self.settled().await;
        let state = &mut *guard;
        ready(state)?;
        let bag = self.bag_of(state, by).await?;
        let now = now_ms();
        let auction = state.auctions.get(id).ok_or_else(gone)?;
        let before = auction.leader().map(|(who, _)| who);
        let step = auction.bid(&state.economy, (by, bag), amount, now)?;
        self.advance(state, id, step, now).await?;
        Ok(before)
    }

    pub async fn auction_cancel(&self, seller: AccountId, id: &str) -> ComfortResult<()> {
        self.market()?;
        let mut guard = self.settled().await;
        let state = &mut *guard;
        ready(state)?;
        // Checked before a container is created for a stranger.
        let auction = state.auctions.get(id).ok_or_else(gone)?;
        auction.cancel(seller, auction.terms().return_to)?;
        let to = self.stock_for(state, seller).await?;
        let step = state
            .auctions
            .get(id)
            .ok_or_else(gone)?
            .cancel(seller, to)?;
        self.advance(state, id, step, now_ms()).await?;
        self.forget(state, id).await;
        self.collect(state, seller).await
    }

    /// Ends any auction and returns goods and bid. The caller checks who may do
    /// this. Returns the accounts that got something back.
    pub async fn auction_void(&self, id: &str) -> ComfortResult<Vec<AccountId>> {
        self.market()?;
        let mut guard = self.settled().await;
        let state = &mut *guard;
        ready(state)?;
        let auction = state.auctions.get(id).ok_or_else(gone)?;
        let seller = auction.terms().seller;
        let mut touched = vec![seller];
        touched.extend(auction.leader().map(|(who, _)| who));
        let to = self.stock_for(state, seller).await?;
        let step = state.auctions.get(id).ok_or_else(gone)?.void(to)?;
        self.advance(state, id, step, now_ms()).await?;
        self.forget(state, id).await;
        self.collect(state, seller).await?;
        Ok(touched)
    }

    /// Lines for the auction list, the next to end first.
    pub async fn auctions(&self, viewer: AccountId) -> Vec<Auctioned> {
        let state = self.settled().await;
        let now = now_ms();
        let mut all: Vec<_> = state
            .auctions
            .values()
            .filter(|a| !a.is_settled())
            .collect();
        all.sort_by_key(|a| a.ends_at());
        let line = |a: &&crate::storage::StoredAuction| {
            let t = a.terms();
            Auctioned {
                id: a.id().to_string(),
                item: t.item,
                count: t.count,
                next_bid: a.next_bid(),
                left_ms: a.ends_at().saturating_sub(now),
                yours: t.seller == viewer,
                leading: a.leader().is_some_and(|(who, _)| who == viewer),
                bids: a.leader().is_some(),
            }
        };
        all.iter().map(line).collect()
    }

    pub async fn offer_open(
        &self,
        seller: AccountId,
        (kind, bundle): (u64, u32),
        price: u64,
        bundles: u32,
    ) -> ComfortResult<String> {
        self.market()?;
        let kind = sellable(kind)?;
        let mut guard = self.settled().await;
        let state = &mut *guard;
        ready(state)?;
        let own = state.offers.values().filter(|o| o.seller == seller).count();
        if state.offers.len() >= MAX_LISTED || own >= MAX_PER_ACCOUNT {
            return Err(ComfortError::limit_exceeded("too many offers"));
        }
        let count = bundle
            .checked_mul(bundles)
            .ok_or_else(|| ComfortError::validation("too many items"))?;
        let stock = self.deposit(state, seller, kind, count).await?;
        let id = state.economy.revision().to_string();
        let offer = Offer::new(seller, stock, (kind, bundle), credit(), price)?;
        let saved = self
            .change_offers(state, |all| {
                all.insert(id.clone(), offer);
            })
            .await;
        if saved.is_err() {
            self.collect(state, seller).await?;
        }
        saved.map(|()| id)
    }
    /// Stores the offers with a change. They are one record, so it is complete or
    /// did not happen.
    async fn change_offers(
        &self,
        state: &mut State,
        change: impl FnOnce(&mut BTreeMap<String, Offer>),
    ) -> ComfortResult<()> {
        let mut next = state.offers.clone();
        change(&mut next);
        match self.repo().save_offers(&next, state.offers_version).await {
            Ok(version) => {
                (state.offers, state.offers_version) = (next, version);
                Ok(())
            }
            Err(error) => {
                self.resync(state).await?;
                match state.offers == next {
                    true => Ok(()),
                    false => Err(error),
                }
            }
        }
    }
    /// Returns the seller. `version` is the one shown in the list.
    pub async fn offer_buy(
        &self,
        buyer: AccountId,
        id: &str,
        version: u32,
        bundles: u32,
    ) -> ComfortResult<AccountId> {
        self.market()?;
        let mut guard = self.settled().await;
        let state = &mut *guard;
        ready(state)?;
        let bag = self.bag_of(state, buyer).await?;
        let offer = state.offers.get(id).ok_or_else(gone)?.clone();
        let key = format!("sale:{id}:{}", state.economy.revision());
        let tx = offer.buy(&key, (buyer, bag), bundles, version, Fee::default())?;
        self.transact(state, tx).await?;
        Ok(offer.seller)
    }
    pub async fn offer_reprice(&self, actor: AccountId, id: &str, price: u64) -> ComfortResult<()> {
        self.market()?;
        let mut guard = self.settled().await;
        let state = &mut *guard;
        ready(state)?;
        let mut offer = state.offers.get(id).ok_or_else(gone)?.clone();
        offer.reprice(actor, price)?;
        self.change_offers(state, |all| {
            all.insert(id.into(), offer);
        })
        .await
    }
    pub async fn offer_close(&self, actor: AccountId, id: &str) -> ComfortResult<()> {
        self.market()?;
        let mut guard = self.settled().await;
        let state = &mut *guard;
        ready(state)?;
        if state.offers.get(id).ok_or_else(gone)?.seller != actor {
            return Err(ComfortError::forbidden("not your offer"));
        }
        self.change_offers(state, |all| {
            all.remove(id);
        })
        .await?;
        self.collect(state, actor).await
    }
    pub async fn offers(&self, viewer: AccountId) -> Vec<Offered> {
        let state = self.settled().await;
        let line = |(id, o): (&String, &Offer)| Offered {
            id: id.clone(),
            version: o.version(),
            item: o.item,
            count: o.bundle,
            price: o.price,
            packs: o.available(&state.economy),
            yours: o.seller == viewer,
        };
        state.offers.iter().map(line).collect()
    }

    pub async fn bag_id(&self, account: AccountId) -> ComfortResult<ContainerId> {
        let mut state = self.settled().await;
        self.bag_of(&mut state, account).await
    }
    /// What a side of a trade gives.
    pub fn parcel(dirt: u32, rock: u32, credits: u64) -> Bundle {
        let mut out = Bundle::default();
        for (raw, n) in [(2, dirt), (10, rock)] {
            if n > 0 {
                out = out.item(item(raw), n);
            }
        }
        match credits {
            0 => out,
            n => out.money(&credit(), n),
        }
    }
    /// Dirt, rock and credits of a bundle made by [`Self::parcel`].
    pub fn unpack(bundle: &Bundle) -> (u32, u32, u64) {
        let count = |raw| bundle.items.get(&item(raw)).copied().unwrap_or(0);
        let credits = bundle.money.get(&credit()).copied().unwrap_or(0);
        (count(2), count(10), credits)
    }
    pub async fn settle_trade(&self, trade: &Trade) -> ComfortResult<()> {
        self.market()?;
        let mut guard = self.settled().await;
        ready(&guard)?;
        self.transact(&mut guard, trade.settle()?).await
    }

    /// Ends auctions whose time is over and delivers what waited for room.
    pub async fn market_tick(&self) -> Vec<Notice> {
        let mut out = Vec::new();
        let now = now_ms();
        {
            // Most steps have nothing to do and must not wait for the disk.
            let state = self.state.lock().await;
            // A clock that was set back must not stop the market for long.
            let due = now >= state.next_market || state.next_market - now > TICK_MS;
            if !self.options.market || state.failed || !due {
                return out;
            }
        }
        let mut guard = self.settled().await;
        let state = &mut *guard;
        if state.failed {
            return out;
        }
        state.next_market = now + TICK_MS;
        let ended = |a: &crate::storage::StoredAuction| a.is_settled() || now >= a.ends_at();
        let ids: Vec<_> = state
            .auctions
            .iter()
            .filter(|(_, a)| ended(a))
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            if let Err(error) = self.settle(state, &id, now, &mut out).await {
                eprintln!("qa auction {id} not settled: {}", error.code());
            }
            if state.failed {
                return out;
            }
        }
        out
    }
    async fn settle(
        &self,
        state: &mut State,
        id: &str,
        now: u64,
        out: &mut Vec<Notice>,
    ) -> ComfortResult<()> {
        let auction = state.auctions.get(id).ok_or_else(gone)?;
        if !auction.is_settled() {
            let (terms, leader) = (auction.terms().clone(), auction.leader());
            let winner = leader.map_or(terms.seller, |(who, _)| who);
            // A full bag must not hold up the payment of the seller.
            let to = self.stock_for(state, winner).await?;
            let step = state
                .auctions
                .get(id)
                .ok_or_else(gone)?
                .settle_into(to, now)?;
            self.advance(state, id, step, now).await?;
            self.collect(state, winner).await?;
            let goods = format!("{} {}", terms.count, label(terms.item));
            match leader {
                Some((who, price)) => out.extend([
                    Notice {
                        account: who,
                        text: format!("You won {goods} for {price} credits."),
                    },
                    Notice {
                        account: terms.seller,
                        text: format!("{goods} sold for {price} credits."),
                    },
                ]),
                None => out.push(Notice {
                    account: terms.seller,
                    text: format!("Nobody bid on {goods}. Your goods were returned."),
                }),
            }
        }
        self.forget(state, id).await;
        Ok(())
    }
    /// Fetches goods that waited for room.
    pub async fn claim(&self, account: AccountId) -> ComfortResult<()> {
        self.market()?;
        let mut guard = self.settled().await;
        ready(&guard)?;
        self.collect(&mut guard, account).await
    }
}
fn gone() -> ComfortError {
    ComfortError::not_found("no such listing")
}

#[cfg(test)]
mod tests {
    use super::super::tests::{order, who, Dir, Faulty};
    use super::*;
    use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

    const ON: Options = Options {
        blocks: false,
        market: true,
        features: false,
    };
    const LONG: u64 = 3_600_000;

    /// Credits of accounts 1 to 3 and their dirt, once nothing is on sale.
    async fn totals(ledger: &Ledger) -> ([i32; 3], [u16; 3]) {
        let mut out = ([0; 3], [0; 3]);
        for n in 0..3 {
            let (bag, credits, _) = ledger.bag(who(n as u64 + 1)).await.unwrap();
            out.0[n] = credits;
            out.1[n] = bag.iter().find(|(i, _)| *i == 2).map_or(0, |(_, n)| *n);
        }
        out
    }
    /// Money and items exist exactly once, whatever state the market is in.
    async fn audit(ledger: &Ledger) {
        let (credits, _) = totals(ledger).await;
        let state = ledger.state.lock().await;
        assert!(state.economy.wallets().reconcile().is_empty());
        assert!(state.economy.reconcile_items().is_empty());
        let running = state.auctions.values().filter(|a| !a.is_settled());
        let held: u64 = running.filter_map(|a| a.leader()).map(|(_, n)| n).sum();
        let owned: i32 = credits.iter().sum();
        let issued = state.economy.wallets().issued(&credit());
        assert_eq!(issued, owned as u64 + held, "stranded credits");
    }
    async fn supply(ledger: &Ledger) {
        ledger.purchase(who(1), order(1, 50, 0, 10)).await.unwrap();
        totals(ledger).await;
    }
    /// Lets the time of all auctions run out.
    async fn finish(ledger: &Ledger) -> Vec<Notice> {
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        ledger.state.lock().await.next_market = 0;
        ledger.market_tick().await
    }

    #[tokio::test]
    async fn auctions_sell_refund_expire_and_survive_restarts() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(ON).await;
        supply(&ledger).await;
        let [a, b, c] = [1, 2, 3].map(who);
        assert!(ledger.auction_open(a, (2, 51), 10, LONG).await.is_err());
        assert!(ledger.auction_open(a, (18, 1), 10, LONG).await.is_err());
        let id = ledger.auction_open(a, (2, 20), 10, LONG).await?;
        assert_eq!(totals(&ledger).await.1, [30, 0, 0], "set aside");
        assert!(ledger.auction_bid(a, &id, 10).await.is_err(), "own");
        assert!(ledger.auction_bid(b, &id, 9).await.is_err(), "too low");
        assert!(ledger.auction_bid(b, &id, 101).await.is_err(), "poor");
        assert_eq!(ledger.auction_bid(b, &id, 10).await?, None);
        assert!(ledger.auction_bid(b, &id, 20).await.is_err(), "leads");
        assert!(ledger.auction_cancel(a, &id).await.is_err(), "has a bid");
        assert!(ledger.auction_cancel(c, &id).await.is_err(), "stranger");
        assert_eq!(ledger.auction_bid(c, &id, 30).await?, Some(b));
        assert_eq!(totals(&ledger).await.0, [90, 100, 70]);
        audit(&ledger).await;
        // A crash while it runs, without any chance to save.
        drop(ledger);
        let ledger = dir.open_with(ON).await;
        audit(&ledger).await;
        assert!(finish(&ledger).await.is_empty(), "still running");
        let ends = ledger.state.lock().await.auctions[&id].ends_at();
        {
            let mut guard = ledger.state.lock().await;
            let state = &mut *guard;
            let mut out = Vec::new();
            ledger.settle(state, &id, ends, &mut out).await?;
            assert_eq!(out.len(), 2);
            assert!(ledger.settle(state, &id, ends, &mut out).await.is_err());
        }
        assert_eq!(totals(&ledger).await, ([120, 100, 70], [30, 0, 20]));
        // Nobody bids on this one.
        let id = ledger.auction_open(a, (2, 5), 10, 40).await?;
        assert_eq!(finish(&ledger).await.len(), 1);
        assert!(ledger.auction_bid(b, &id, 10).await.is_err());
        let id = ledger.auction_open(a, (2, 5), 10, LONG).await?;
        ledger.auction_cancel(a, &id).await?;
        assert!(ledger.auction_cancel(a, &id).await.is_err());
        assert_eq!(totals(&ledger).await, ([120, 100, 70], [30, 0, 20]));
        // An operator ends one with a bid. Goods and credits go back.
        let id = ledger.auction_open(a, (2, 5), 10, LONG).await?;
        ledger.auction_bid(b, &id, 10).await?;
        assert_eq!(ledger.auction_void(&id).await?, [a, b]);
        assert!(ledger.auction_void(&id).await.is_err());
        assert_eq!(totals(&ledger).await, ([120, 100, 70], [30, 0, 20]));
        audit(&ledger).await;
        ledger.close().await
    }

    #[tokio::test]
    async fn every_step_is_exact_when_replies_get_lost() -> ComfortResult<()> {
        let fired = std::cell::Cell::new(0);
        for kind in [1u8, 2, 101, 102] {
            // The write that fails, counted within one step.
            for skip in 0..5u8 {
                let store = Faulty(
                    WalStorage::in_memory(),
                    AtomicU8::new(0),
                    Default::default(),
                );
                let ledger = Ledger::start(Backend::Faulty(Box::new(store)), ON).await?;
                supply(&ledger).await;
                let [a, b, c] = [1, 2, 3].map(who);
                let fault = || match &*ledger.backend {
                    // Values from 10 count down to a fault, see `Faulty`.
                    Backend::Faulty(f) => f.1.store(10 * skip + kind, Relaxed),
                    _ => unreachable!(),
                };
                let clear = || match &*ledger.backend {
                    Backend::Faulty(f) => {
                        fired.set(fired.get() + u32::from(f.1.load(Relaxed) == 0));
                        f.1.store(0, Relaxed)
                    }
                    _ => unreachable!(),
                };
                macro_rules! until_done {
                    ($step:expr) => {{
                        fault();
                        let first = $step;
                        clear();
                        audit(&ledger).await;
                        match first {
                            Ok(done) => done,
                            Err(_) => $step?,
                        }
                    }};
                }
                let id = until_done!(ledger.auction_open(a, (2, 20), 10, LONG).await);
                assert_eq!(ledger.auctions(a).await.len(), 1);
                until_done!(ledger.auction_bid(b, &id, 10).await);
                until_done!(ledger.auction_bid(c, &id, 30).await);
                fault();
                let ends = ledger.state.lock().await.auctions[&id].ends_at();
                for _ in 0..3 {
                    let mut guard = ledger.state.lock().await;
                    let state = &mut *guard;
                    let _ = ledger.settle(state, &id, ends, &mut Vec::new()).await;
                }
                clear();
                ledger.claim(c).await?;
                audit(&ledger).await;
                let first = totals(&ledger).await;
                assert_eq!(first, ([120, 100, 70], [30, 0, 20]), "{kind} {skip}");
                let id = until_done!(ledger.auction_open(a, (2, 5), 10, LONG).await);
                fault();
                let _ = ledger.auction_cancel(a, &id).await;
                clear();
                let _ = ledger.auction_cancel(a, &id).await;
                ledger.claim(a).await?;
                assert_eq!(totals(&ledger).await, first, "{kind} {skip}");
                assert!(ledger.auctions(a).await.is_empty());
            }
        }
        assert!(fired.get() > 40, "only {} faults", fired.get());
        Ok(())
    }

    #[tokio::test]
    async fn an_unreachable_store_stops_the_market_until_a_restart() -> ComfortResult<()> {
        let mut stopped = 0;
        for (skip, class) in (0..4u8).flat_map(|n| [(n, 0u8), (n, 100)]) {
            for step in 0..3 {
                let store = Faulty(
                    WalStorage::in_memory(),
                    AtomicU8::new(0),
                    Default::default(),
                );
                let ledger = Ledger::start(Backend::Faulty(Box::new(store)), ON).await?;
                supply(&ledger).await;
                let [a, b, c] = [1, 2, 3].map(who);
                let id = ledger.auction_open(a, (2, 20), 10, LONG).await?;
                ledger.auction_bid(b, &id, 10).await?;
                let set = |ledger: &Ledger, n| match &*ledger.backend {
                    Backend::Faulty(f) => f.1.store(n, Relaxed),
                    _ => unreachable!(),
                };
                set(&ledger, class + 10 * skip + 3);
                let ok = match step {
                    0 => ledger.auction_bid(c, &id, 30).await.is_ok(),
                    1 => ledger.auction_open(a, (2, 5), 10, LONG).await.is_ok(),
                    _ => {
                        let mut guard = ledger.state.lock().await;
                        let state = &mut *guard;
                        let ends = state.auctions[&id].ends_at();
                        ledger
                            .settle(state, &id, ends, &mut Vec::new())
                            .await
                            .is_ok()
                    }
                };
                set(&ledger, 0);
                if !ok {
                    stopped += 1;
                    assert!(ledger.auction_bid(c, &id, 50).await.is_err(), "fail closed");
                }
                // What was stored decides, and it is complete either way.
                let Ledger { backend, .. } = ledger;
                let ledger = Ledger::start(Arc::try_unwrap(backend).ok().unwrap(), ON).await?;
                audit(&ledger).await;
                let dirt: u16 = totals(&ledger).await.1.iter().sum();
                let state = ledger.state.lock().await;
                let sale = |a: &&StoredAuction| !a.is_settled();
                let listed: u32 = state
                    .auctions
                    .values()
                    .filter(sale)
                    .map(|a| a.terms().count)
                    .sum();
                assert_eq!(u32::from(dirt) + listed, 50, "{class} {skip} {step}");
            }
        }
        assert!(stopped > 5, "{stopped}");
        Ok(())
    }

    #[tokio::test]
    async fn simultaneous_bids_leave_one_leader() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = std::sync::Arc::new(dir.open_with(ON).await);
        supply(&ledger).await;
        let id = ledger.auction_open(who(1), (2, 20), 10, LONG).await?;
        let mut tasks = Vec::new();
        for n in 0..60u64 {
            let (ledger, id) = (ledger.clone(), id.clone());
            tasks.push(tokio::spawn(async move {
                // Some amounts are sent twice, as by an impatient player.
                let amount = 10 + n / 2;
                ledger
                    .auction_bid(who(2 + n % 2), &id, amount)
                    .await
                    .is_ok()
            }));
        }
        let mut won = 0;
        for t in tasks {
            won += usize::from(t.await.unwrap());
        }
        assert!(won > 0);
        audit(&ledger).await;
        let leader = ledger.state.lock().await.auctions[&id].leader().unwrap();
        let credits = totals(&ledger).await.0;
        let expected = |n: u64| {
            100 - if leader.0 == who(n) {
                leader.1 as i32
            } else {
                0
            }
        };
        assert_eq!(credits, [90, expected(2), expected(3)]);
        Ok(())
    }

    #[tokio::test]
    async fn offers_and_trades_exchange_all_or_nothing() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(ON).await;
        supply(&ledger).await;
        let [a, b, c] = [1, 2, 3].map(who);
        let id = ledger.offer_open(a, (2, 5), 20, 3).await?;
        assert_eq!(totals(&ledger).await.1, [35, 0, 0]);
        assert!(ledger.offer_buy(b, &id, 2, 1).await.is_err(), "version");
        assert!(ledger.offer_buy(b, &id, 1, 4).await.is_err(), "stock");
        assert!(ledger.offer_buy(a, &id, 1, 1).await.is_err(), "own");
        assert_eq!(ledger.offer_buy(b, &id, 1, 2).await?, a);
        assert!(ledger.offer_reprice(b, &id, 1).await.is_err());
        ledger.offer_reprice(a, &id, 100).await?;
        assert!(ledger.offer_buy(b, &id, 2, 1).await.is_err(), "poor");
        drop(ledger);
        let ledger = dir.open_with(ON).await;
        assert_eq!(ledger.offers(a).await.len(), 1);
        assert!(ledger.offer_close(b, &id).await.is_err());
        ledger.offer_close(a, &id).await?;
        assert_eq!(totals(&ledger).await, ([130, 60, 100], [40, 10, 0]));

        let trade = |x: Bundle, y: Bundle, key: &'static str| {
            let ledger = &ledger;
            async move {
                let sides = [(b, ledger.bag_id(b).await?), (c, ledger.bag_id(c).await?)];
                let mut t = Trade::new(key, sides[0], sides[1])?;
                t.offer(b, x)?;
                let v = t.offer(c, y)?;
                t.accept(b, v)?;
                assert!(t.accept(c, v)?);
                ledger.settle_trade(&t).await?;
                // A repeated request repeats the receipt.
                ledger.settle_trade(&t).await
            }
        };
        let p = Ledger::parcel;
        trade(p(4, 0, 0), p(0, 0, 25), "t1").await?;
        assert_eq!(totals(&ledger).await, ([130, 85, 75], [40, 6, 4]));
        assert!(trade(p(7, 0, 0), p(0, 0, 1), "t2").await.is_err());
        assert!(trade(p(1, 0, 0), p(0, 0, 76), "t3").await.is_err());
        // More than a bag may hold is refused as a whole.
        ledger.purchase(c, order(9, 195, 0, 1)).await?;
        assert!(trade(p(2, 0, 0), p(0, 0, 0), "t4").await.is_err());
        audit(&ledger).await;
        Ok(())
    }

    #[tokio::test]
    async fn full_bags_do_not_hold_up_sellers() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(ON).await;
        supply(&ledger).await;
        let [a, b] = [1, 2].map(who);
        ledger.purchase(b, order(7, 195, 0, 1)).await?;
        let id = ledger.auction_open(a, (2, 20), 10, LONG).await?;
        ledger.auction_bid(b, &id, 10).await?;
        let ends = ledger.state.lock().await.auctions[&id].ends_at();
        {
            let mut guard = ledger.state.lock().await;
            let state = &mut *guard;
            ledger.settle(state, &id, ends, &mut Vec::new()).await?;
        }
        let (credits, dirt) = totals(&ledger).await;
        assert_eq!((credits[0], dirt[1]), (100, 200), "paid, partly delivered");
        // The rest waits through a restart and comes once there is room.
        drop(ledger);
        let ledger = dir.open_with(ON).await;
        let id = ledger.offer_open(b, (2, 100), 5, 1).await?;
        ledger.claim(b).await?;
        assert_eq!(totals(&ledger).await.1[1], 115);
        ledger.offer_close(b, &id).await?;
        audit(&ledger).await;
        Ok(())
    }

    #[tokio::test]
    async fn everything_is_refused_while_the_market_is_off() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(ON).await;
        supply(&ledger).await;
        let id = ledger.auction_open(who(1), (2, 20), 10, 40).await?;
        drop(ledger);
        let ledger = dir.open_with(Options::default()).await;
        assert!(ledger.auction_bid(who(2), &id, 10).await.is_err());
        assert!(finish(&ledger).await.is_empty());
        assert_eq!(totals(&ledger).await.1, [30, 0, 0], "kept, not lost");
        drop(ledger);
        let ledger = dir.open_with(ON).await;
        assert_eq!(finish(&ledger).await.len(), 1);
        assert_eq!(totals(&ledger).await.1, [50, 0, 0]);
        Ok(())
    }
}
