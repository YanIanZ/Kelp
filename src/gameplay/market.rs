//! Player shops and auctions. Goods wait in a container of kind
//! [`Escrow`](crate::inventory::ContainerKind::Escrow) and bids in an escrow, so
//! nothing on sale can be spent elsewhere. Every step returns one transaction.
use crate::base::{
    num, AccountId, ComfortError, ComfortResult, ContainerId, CurrencyId, IdempotencyKey, ItemId,
    TransactionId,
};
use crate::economy::{Economy, Entry, Holder, TransactionBuilder};
use serde::{Deserialize, Serialize};

/// Percentage kept by the game, rounded down in favour of the seller.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Fee(u8);

impl Fee {
    pub fn percent(percent: u8) -> ComfortResult<Self> {
        if percent > 50 {
            return Err(ComfortError::validation("fee must be at most 50 percent"));
        }
        Ok(Self(percent))
    }
    pub fn of(self, amount: u64) -> ComfortResult<u64> {
        num::scale(amount, u64::from(self.0), 100)
    }
}
impl TryFrom<u8> for Fee {
    type Error = ComfortError;
    fn try_from(percent: u8) -> ComfortResult<Self> {
        Self::percent(percent)
    }
}
impl From<Fee> for u8 {
    fn from(f: Fee) -> u8 {
        f.0
    }
}

/// Pays `amount` from a holder to the seller, minus the fee.
fn payout(
    tx: TransactionBuilder,
    from: Holder,
    seller: AccountId,
    currency: &CurrencyId,
    amount: u64,
    fee: Fee,
) -> ComfortResult<TransactionBuilder> {
    let kept = fee.of(amount)?;
    let mut tx = tx.money(
        Some(from),
        Some(Holder::Account(seller)),
        currency,
        amount - kept,
    );
    if kept > 0 {
        tx = tx.money(Some(from), None, currency, kept);
    }
    Ok(tx)
}

/// Goods a player sells at a fixed price from their own stock container.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    pub seller: AccountId,
    pub stock: ContainerId,
    pub item: ItemId,
    /// Items sold together.
    pub bundle: u32,
    pub currency: CurrencyId,
    /// Price of one bundle.
    pub price: u64,
    /// Increases with every change, so nobody pays a price they were not shown.
    version: u32,
}

impl Offer {
    pub fn new(
        seller: AccountId,
        stock: ContainerId,
        (item, bundle): (ItemId, u32),
        currency: CurrencyId,
        price: u64,
    ) -> ComfortResult<Self> {
        if bundle == 0 || price == 0 {
            return Err(ComfortError::validation(
                "price and amount must be positive",
            ));
        }
        Ok(Self {
            seller,
            stock,
            item,
            bundle,
            currency,
            price,
            version: 1,
        })
    }
    pub fn version(&self) -> u32 {
        self.version
    }
    pub fn reprice(&mut self, actor: AccountId, price: u64) -> ComfortResult<()> {
        if actor != self.seller {
            return Err(ComfortError::forbidden("not your offer"));
        }
        if price == 0 {
            return Err(ComfortError::validation("price must be positive"));
        }
        self.price = price;
        self.version += 1;
        Ok(())
    }
    /// Bundles in stock.
    pub fn available(&self, economy: &Economy) -> u64 {
        economy
            .containers()
            .get(self.stock)
            .map_or(0, |c| c.available(self.item) / u64::from(self.bundle))
    }
    /// `version` is the one shown to the buyer.
    pub fn buy(
        &self,
        key: &str,
        (buyer, bag): (AccountId, ContainerId),
        bundles: u32,
        version: u32,
        fee: Fee,
    ) -> ComfortResult<TransactionBuilder> {
        if version != self.version {
            return Err(ComfortError::conflict("the offer has changed"));
        }
        if buyer == self.seller {
            return Err(ComfortError::validation("cannot buy from yourself"));
        }
        let total = num::mul(self.price, u64::from(bundles))?;
        let count = num::convert(num::mul(u64::from(self.bundle), u64::from(bundles))?)?;
        let tx = TransactionBuilder::new(key, "shop sale")?;
        let from = Holder::Account(buyer);
        Ok(payout(tx, from, self.seller, &self.currency, total, fee)?
            .move_items(self.stock, bag, self.item, count))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Bid {
    by: AccountId,
    bag: ContainerId,
    amount: u64,
}

/// Terms chosen by the seller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuctionTerms {
    pub seller: AccountId,
    /// Receives the goods if nobody bids.
    pub return_to: ContainerId,
    /// Holds the goods until the end. Nothing else may use it.
    pub stock: ContainerId,
    pub item: ItemId,
    pub count: u32,
    pub currency: CurrencyId,
    pub minimum: u64,
    /// Smallest raise over the previous bid.
    pub step: u64,
    pub ends_at: u64,
    pub fee: Fee,
}

/// Bids arriving this late extend the auction by the same time.
const LATE_MS: u64 = 30_000;
/// Extensions stop this long after the planned end.
const MAX_EXTENSION_MS: u64 = 600_000;

/// Ascending auction. The current bid is kept in escrow, and outbidding returns
/// it in the same transaction that takes the new one.
///
/// Every action has two parts: a method returns the transaction, and
/// [`Self::confirm`] records it with the receipt once it is committed. Without a
/// confirmation nothing has changed, so a failed payment needs no cleanup.
///
/// A server that must survive crashes uses
/// [`Repository::commit_auction`](crate::storage::Repository::commit_auction)
/// instead of calling these parts itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Auction {
    id: String,
    terms: AuctionTerms,
    /// Transaction that names the escrow.
    escrow: Option<TransactionId>,
    bid: Option<Bid>,
    bids: u32,
    ends_at: u64,
    settled: bool,
    /// Settled by returning everything instead of selling.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    cancelled: bool,
    /// Step stored before its payment. Its receipt tells whether it happened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending: Option<Change>,
}

/// Proposed step of an auction.
#[derive(Clone, Debug)]
pub struct AuctionStep {
    pub transaction: TransactionBuilder,
    key: IdempotencyKey,
    change: Change,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Change {
    Bid(Bid, u64),
    Settle,
    Cancel,
}

impl AuctionStep {
    pub fn key(&self) -> &IdempotencyKey {
        &self.key
    }
}

impl Auction {
    /// `id` must be unique for all time and not contain `#`. The goods must already be in `stock`.
    pub fn open(id: &str, terms: AuctionTerms, economy: &Economy, now: u64) -> ComfortResult<Self> {
        IdempotencyKey::parse(format!("auction:{id}:4294967295"))?;
        if id.contains('#') {
            return Err(ComfortError::validation("invalid auction ID"));
        }
        if terms.count == 0 || terms.minimum == 0 || terms.step == 0 || terms.ends_at <= now {
            return Err(ComfortError::validation("invalid auction terms"));
        }
        let stock = economy.containers().get(terms.stock)?;
        if terms.stock == terms.return_to || !stock.contains(terms.item, terms.count) {
            return Err(ComfortError::conflict("goods are not in stock"));
        }
        let ends_at = terms.ends_at;
        Ok(Self {
            id: id.into(),
            terms,
            escrow: None,
            bid: None,
            bids: 0,
            ends_at,
            settled: false,
            cancelled: false,
            pending: None,
        })
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn terms(&self) -> &AuctionTerms {
        &self.terms
    }
    pub fn ends_at(&self) -> u64 {
        self.ends_at
    }
    /// Sold, returned or cancelled. Nothing is held any more.
    pub fn is_settled(&self) -> bool {
        self.settled
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }
    /// A step was stored and its outcome is not known yet.
    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }
    /// Start of the keys of all receipts that belong to this auction.
    pub fn receipt_prefix(&self) -> String {
        format!("auction:{}:", self.id)
    }
    pub fn leader(&self) -> Option<(AccountId, u64)> {
        self.bid.as_ref().map(|b| (b.by, b.amount))
    }
    /// Smallest amount the next bid needs.
    pub fn next_bid(&self) -> u64 {
        self.bid.as_ref().map_or(self.terms.minimum, |b| {
            b.amount.saturating_add(self.terms.step)
        })
    }

    /// Key that the next step of this kind uses.
    fn key(&self, change: &Change) -> ComfortResult<IdempotencyKey> {
        IdempotencyKey::parse(match change {
            Change::Bid(..) => format!("auction:{}:{}", self.id, self.bids),
            // The same key, so that an auction can only end once.
            Change::Settle | Change::Cancel => format!("auction:{}:end", self.id),
        })
    }
    fn step(&self, change: Change) -> ComfortResult<AuctionStep> {
        if self.pending.is_some() {
            return Err(ComfortError::conflict("an earlier step is unresolved"));
        }
        let key = self.key(&change)?;
        Ok(AuctionStep {
            transaction: TransactionBuilder::new(key.as_str(), "auction")?,
            key,
            change,
        })
    }

    /// Notes a step that is about to be paid. Until [`Self::confirm`] or
    /// [`Self::resolve`] no other step is accepted.
    pub(crate) fn begin(&mut self, step: &AuctionStep) -> ComfortResult<()> {
        if self.settled || self.pending.is_some() || self.key(&step.change)? != step.key {
            return Err(ComfortError::conflict("the auction has changed"));
        }
        self.pending = Some(step.change.clone());
        Ok(())
    }
    /// Completes or drops a noted step after a restart. `economy` must contain
    /// every stored commit.
    pub(crate) fn resolve(&mut self, economy: &Economy) -> ComfortResult<()> {
        let Some(change) = self.pending.clone() else {
            return Ok(());
        };
        let key = self.key(&change)?;
        match economy.receipt_for(&key) {
            Some(receipt) => self.record(change, receipt),
            None if economy.is_used(&key) => Err(ComfortError::storage(format!(
                "receipt {key} was archived before its auction was resolved"
            ))),
            None => {
                self.pending = None;
                Ok(())
            }
        }
    }

    pub fn bid(
        &self,
        economy: &Economy,
        (by, bag): (AccountId, ContainerId),
        amount: u64,
        now: u64,
    ) -> ComfortResult<AuctionStep> {
        if self.settled || now >= self.ends_at {
            return Err(ComfortError::conflict("the auction has ended"));
        }
        if by == self.terms.seller {
            return Err(ComfortError::validation("cannot bid on your own auction"));
        }
        if amount < self.next_bid() {
            return Err(ComfortError::conflict(format!(
                "bid at least {}",
                self.next_bid()
            )));
        }
        if self.bid.as_ref().is_some_and(|b| b.by == by) {
            return Err(ComfortError::conflict("you already lead"));
        }
        if economy.containers().get(bag)?.owner() != Some(by) {
            return Err(ComfortError::forbidden("not your container"));
        }
        let mut step = self.step(Change::Bid(Bid { by, bag, amount }, now))?;
        let currency = &self.terms.currency;
        // The first bid opens an escrow named after its own transaction.
        let escrow = Holder::Escrow(match self.escrow {
            Some(id) => id,
            None => economy.next_transaction(&step.key)?,
        });
        if let Some(old) = &self.bid {
            step.transaction = step.transaction.money(
                Some(escrow),
                Some(Holder::Account(old.by)),
                currency,
                old.amount,
            );
        }
        step.transaction =
            step.transaction
                .money(Some(Holder::Account(by)), Some(escrow), currency, amount);
        Ok(step)
    }

    /// Exchanges goods and money after the end, or returns the goods. If the
    /// winner has no room, use [`Self::settle_into`].
    pub fn settle(&self, now: u64) -> ComfortResult<AuctionStep> {
        let to = self.bid.as_ref().map_or(self.terms.return_to, |b| b.bag);
        self.settle_into(to, now)
    }
    /// Delivers to another container, such as one attached to a letter. The
    /// caller makes sure that it belongs to the recipient.
    pub fn settle_into(&self, to: ContainerId, now: u64) -> ComfortResult<AuctionStep> {
        if self.settled {
            return Err(ComfortError::conflict("the auction is already settled"));
        }
        if now < self.ends_at {
            return Err(ComfortError::conflict("the auction is still running"));
        }
        let t = &self.terms;
        let mut step = self.step(Change::Settle)?;
        step.transaction = step.transaction.move_items(t.stock, to, t.item, t.count);
        if let (Some(bid), Some(escrow)) = (&self.bid, self.escrow) {
            step.transaction = payout(
                step.transaction,
                Holder::Escrow(escrow),
                t.seller,
                &t.currency,
                bid.amount,
                t.fee,
            )?;
        }
        Ok(step)
    }

    /// Withdraws the goods. Sellers can do so until somebody has bid.
    pub fn cancel(&self, actor: AccountId, to: ContainerId) -> ComfortResult<AuctionStep> {
        if actor != self.terms.seller {
            return Err(ComfortError::forbidden("not your auction"));
        }
        if self.bid.is_some() {
            return Err(ComfortError::conflict("somebody has already bid"));
        }
        self.void(to)
    }
    /// Ends the auction at any time, returning goods and the leading bid. For
    /// operators, so the caller checks who may do this.
    pub fn void(&self, to: ContainerId) -> ComfortResult<AuctionStep> {
        if self.settled {
            return Err(ComfortError::conflict("the auction is already settled"));
        }
        let t = &self.terms;
        let mut step = self.step(Change::Cancel)?;
        step.transaction = step.transaction.move_items(t.stock, to, t.item, t.count);
        if let (Some(bid), Some(escrow)) = (&self.bid, self.escrow) {
            step.transaction = step.transaction.money(
                Some(Holder::Escrow(escrow)),
                Some(Holder::Account(bid.by)),
                &t.currency,
                bid.amount,
            );
        }
        Ok(step)
    }

    /// Records a step whose transaction was committed.
    pub fn confirm(
        &mut self,
        step: AuctionStep,
        receipt: &crate::economy::Receipt,
    ) -> ComfortResult<()> {
        if step.key != self.key(&step.change)?
            || self.pending.as_ref().is_some_and(|p| *p != step.change)
        {
            return Err(ComfortError::conflict("receipt belongs to another step"));
        }
        self.record(step.change, receipt)
    }
    fn record(&mut self, change: Change, receipt: &crate::economy::Receipt) -> ComfortResult<()> {
        if receipt.key != self.key(&change)? || self.settled {
            return Err(ComfortError::conflict("receipt belongs to another step"));
        }
        match change {
            Change::Bid(bid, now) => {
                let paid = receipt.entries.last()
                    == Some(&Entry::Money {
                        from: Some(Holder::Account(bid.by)),
                        to: Some(Holder::Escrow(self.escrow.unwrap_or(receipt.id))),
                        currency: self.terms.currency.clone(),
                        amount: bid.amount,
                    });
                if !paid {
                    return Err(ComfortError::conflict("receipt does not match the bid"));
                }
                self.escrow.get_or_insert(receipt.id);
                self.bid = Some(bid);
                self.bids += 1;
                // Leaves everyone time to answer a bid in the last moment.
                let latest = self.terms.ends_at.saturating_add(MAX_EXTENSION_MS);
                let extended = now.saturating_add(LATE_MS).min(latest);
                self.ends_at = self.ends_at.max(extended);
            }
            Change::Settle => self.settled = true,
            Change::Cancel => (self.settled, self.cancelled) = (true, true),
        }
        self.pending = None;
        Ok(())
    }
}
