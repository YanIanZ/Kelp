use super::wallet::*;
use crate::base::{
    num, AccountId, ComfortError, ComfortResult, ContainerId, CurrencyId, IdempotencyKey, ItemId,
    TransactionId,
};
use crate::inventory::{Container, Containers, InventoryTransaction, ItemStack};
use crate::items::ItemCatalog;
use crate::worlds::WorldEdit;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Amounts of money and items: a price, crafting cost or reward.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bundle {
    pub money: BTreeMap<CurrencyId, u64>,
    pub items: BTreeMap<ItemId, u32>,
}

impl Bundle {
    pub fn money(mut self, currency: &CurrencyId, amount: u64) -> Self {
        *self.money.entry(currency.clone()).or_default() += amount;
        self
    }
    pub fn item(mut self, item: ItemId, count: u32) -> Self {
        *self.items.entry(item).or_default() += count;
        self
    }
    pub fn is_empty(&self) -> bool {
        self.money.is_empty() && self.items.is_empty()
    }
    /// The same bundle `n` times.
    pub fn times(&self, n: u32) -> ComfortResult<Self> {
        Ok(Self {
            money: self
                .money
                .iter()
                .map(|(c, a)| Ok((c.clone(), num::mul(*a, u64::from(n))?)))
                .collect::<ComfortResult<_>>()?,
            items: self
                .items
                .iter()
                .map(|(i, a)| Ok((*i, num::convert(num::mul(u64::from(*a), u64::from(n))?)?)))
                .collect::<ComfortResult<_>>()?,
        })
    }
}

/// One step of a transaction. `None` stands for the game itself, so money or
/// items leaving `None` are created and those entering it are destroyed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Entry {
    Money {
        from: Option<Holder>,
        to: Option<Holder>,
        currency: CurrencyId,
        amount: u64,
    },
    Items {
        from: Option<ContainerId>,
        to: Option<ContainerId>,
        item: ItemId,
        count: u32,
    },
}

impl Entry {
    fn reversed(&self) -> Self {
        match self.clone() {
            Self::Money {
                from,
                to,
                currency,
                amount,
            } => Self::Money {
                from: to,
                to: from,
                currency,
                amount,
            },
            Self::Items {
                from,
                to,
                item,
                count,
            } => Self::Items {
                from: to,
                to: from,
                item,
                count,
            },
        }
    }
}

/// Steps that succeed or fail together.
///
/// ```no_run
/// # use kelp_server::{base::*, economy::*};
/// # fn f(economy: &mut Economy, catalog: &kelp_server::items::ItemCatalog, buyer: AccountId, seller: AccountId,
/// #   bag: ContainerId, shop: ContainerId, pearls: &CurrencyId, rock: ItemId) -> ComfortResult<()> {
/// let sale = TransactionBuilder::new("sale-81", "shop purchase")?
///     .pay(buyer, seller, pearls, 250)
///     .move_items(shop, bag, rock, 10);
/// let receipt = economy.execute(catalog, sale, 0)?;
/// # Ok(()) }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransactionBuilder {
    key: IdempotencyKey,
    reason: String,
    entries: Vec<Entry>,
}

impl TransactionBuilder {
    /// Repeating a key repeats the receipt, not the transaction. Keys starting
    /// with `refund:` or `escrow:` are reserved.
    pub fn new(key: &str, reason: &str) -> ComfortResult<Self> {
        if ["refund:", "escrow:"].iter().any(|p| key.starts_with(p)) {
            return Err(ComfortError::validation("reserved transaction key"));
        }
        Self::reserved(key, reason)
    }
    fn reserved(key: &str, reason: &str) -> ComfortResult<Self> {
        Ok(Self {
            key: IdempotencyKey::parse(key)?,
            reason: reason.into(),
            entries: Vec::new(),
        })
    }
    pub fn entry(mut self, entry: Entry) -> Self {
        self.entries.push(entry);
        self
    }
    pub fn money(
        self,
        from: Option<Holder>,
        to: Option<Holder>,
        currency: &CurrencyId,
        amount: u64,
    ) -> Self {
        self.entry(Entry::Money {
            from,
            to,
            currency: currency.clone(),
            amount,
        })
    }
    pub fn pay(self, from: AccountId, to: AccountId, currency: &CurrencyId, amount: u64) -> Self {
        self.money(
            Some(Holder::Account(from)),
            Some(Holder::Account(to)),
            currency,
            amount,
        )
    }
    pub fn deposit(self, to: AccountId, currency: &CurrencyId, amount: u64) -> Self {
        self.money(None, Some(Holder::Account(to)), currency, amount)
    }
    pub fn withdraw(self, from: AccountId, currency: &CurrencyId, amount: u64) -> Self {
        self.money(Some(Holder::Account(from)), None, currency, amount)
    }
    pub fn move_items(self, from: ContainerId, to: ContainerId, item: ItemId, count: u32) -> Self {
        self.entry(Entry::Items {
            from: Some(from),
            to: Some(to),
            item,
            count,
        })
    }
    /// Takes a cost out of the game.
    pub fn charge(self, account: AccountId, bag: ContainerId, cost: &Bundle) -> Self {
        let this = cost
            .money
            .iter()
            .fold(self, |t, (c, n)| t.withdraw(account, c, *n));
        cost.items.iter().fold(this, |t, (item, n)| {
            t.entry(Entry::Items {
                from: Some(bag),
                to: None,
                item: *item,
                count: *n,
            })
        })
    }
    /// Creates a reward.
    pub fn reward(self, account: AccountId, bag: ContainerId, reward: &Bundle) -> Self {
        let this = reward
            .money
            .iter()
            .fold(self, |t, (c, n)| t.deposit(account, c, *n));
        reward.items.iter().fold(this, |t, (item, n)| {
            t.entry(Entry::Items {
                from: None,
                to: Some(bag),
                item: *item,
                count: *n,
            })
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub id: TransactionId,
    pub key: IdempotencyKey,
    pub reason: String,
    pub at: u64,
    pub entries: Vec<Entry>,
}

/// Receipts something unfinished still relies on. For a stored economy use
/// [`Repository::archive_receipts`](crate::storage::Repository::archive_receipts),
/// which collects them.
#[derive(Clone, Debug, Default)]
pub struct ReceiptPins(Vec<String>);
impl ReceiptPins {
    /// Nothing is pinned.
    pub fn none() -> Self {
        Self::default()
    }
    /// Pins every receipt whose key starts with the prefix.
    pub fn pin(&mut self, prefix: impl Into<String>) {
        self.0.push(prefix.into());
    }
    pub fn contains(&self, receipt: &Receipt) -> bool {
        self.0.iter().any(|p| receipt.key.as_str().starts_with(p))
    }
}

/// Validated change that has not been published. Store [`Prepared::journal`]
/// durably first, then call [`Economy::commit`].
#[derive(Debug)]
pub struct Prepared {
    /// `None` for changes that move no value between owners.
    receipt: Option<Receipt>,
    revision: u64,
    balances: BTreeMap<(Holder, CurrencyId), u64>,
    issued: BTreeMap<CurrencyId, u64>,
    items: InventoryTransaction,
    issued_items: BTreeMap<ItemId, u64>,
    worlds: Vec<WorldEdit>,
    created: Option<Container>,
    replayed: bool,
}

/// Complete effect of one commit as resulting values, so that applying journal
/// entries in order to a snapshot reproduces the state exactly.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalEntry {
    pub sequence: u64,
    receipt: Option<Receipt>,
    /// Receipts after the first, in order, if several commits share this entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    later: Vec<Receipt>,
    balances: Vec<(Holder, CurrencyId, u64)>,
    issued: BTreeMap<CurrencyId, u64>,
    containers: Vec<Container>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    issued_items: BTreeMap<ItemId, u64>,
    /// Tile edits that belong to this commit. The caller applies them with
    /// [`crate::worlds::World::apply_edit`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worlds: Vec<WorldEdit>,
}

impl Prepared {
    pub fn receipt(&self) -> Option<&Receipt> {
        self.receipt.as_ref()
    }
    /// Containers after the change.
    pub fn containers(&self) -> impl Iterator<Item = &Container> {
        self.items.changes()
    }
    /// The key was already used. Committing returns the original receipt and
    /// there is nothing to store.
    pub fn is_replay(&self) -> bool {
        self.replayed
    }
    /// Makes a tile edit part of the same commit.
    pub fn with_world(mut self, edit: WorldEdit) -> Self {
        self.worlds.push(edit);
        self
    }
    pub fn journal(&self) -> JournalEntry {
        let bumped = self.items.changes().cloned().map(Container::bumped);
        JournalEntry {
            sequence: self.revision + 1,
            receipt: self.receipt.clone(),
            later: Vec::new(),
            balances: self
                .balances
                .iter()
                .map(|((h, c), n)| (*h, c.clone(), *n))
                .collect(),
            issued: self.issued.clone(),
            containers: bumped.chain(self.created.clone()).collect(),
            issued_items: self.issued_items.clone(),
            worlds: self.worlds.clone(),
        }
    }
}

/// Money and items under a single commit point.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Economy {
    pub(crate) wallets: Wallets,
    pub(crate) containers: Containers,
    /// Every receipt since the last [`Economy::archive`], oldest first.
    history: Vec<Receipt>,
    /// Keys of all receipts ever, so archiving never permits a replay.
    keys: BTreeMap<IdempotencyKey, TransactionId>,
    revision: u64,
    /// Items in existence, which must equal the contents of all containers.
    issued_items: BTreeMap<ItemId, u64>,
    #[serde(skip)]
    currencies: Currencies,
}

/// Definitions are configuration, not state, and are supplied at startup.
#[derive(Clone, Debug, Default)]
struct Currencies(CurrencyRegistry);
impl PartialEq for Currencies {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for Currencies {}

impl Economy {
    pub fn new(currencies: CurrencyRegistry) -> Self {
        Self {
            currencies: Currencies(currencies),
            ..Self::default()
        }
    }
    /// Reattaches definitions to deserialized state and verifies it.
    pub fn restore(
        mut self,
        currencies: CurrencyRegistry,
        catalog: &ItemCatalog,
    ) -> ComfortResult<Self> {
        self.currencies = Currencies(currencies);
        self.containers.validate(catalog)?;
        if let Some(c) = self.wallets.reconcile().first() {
            return Err(ComfortError::storage(format!(
                "{c} balances do not match issued total"
            )));
        }
        if let Some(item) = self.reconcile_items().first() {
            return Err(ComfortError::storage(format!(
                "{item} stacks do not match issued total"
            )));
        }
        Ok(self)
    }
    pub fn wallets(&self) -> &Wallets {
        &self.wallets
    }
    pub fn containers(&self) -> &Containers {
        &self.containers
    }
    /// Items in existence.
    pub fn issued_items(&self, item: ItemId) -> u64 {
        self.issued_items.get(&item).copied().unwrap_or(0)
    }
    /// Items whose stacks do not add up to the issued total.
    pub fn reconcile_items(&self) -> Vec<ItemId> {
        let mut sums: BTreeMap<ItemId, u64> = self.issued_items.keys().map(|i| (*i, 0)).collect();
        for stack in self.containers.iter().flat_map(Container::stacks) {
            *sums.entry(stack.item).or_default() += u64::from(stack.count);
        }
        sums.into_iter()
            .filter(|(item, sum)| *sum != self.issued_items(*item))
            .map(|(item, _)| item)
            .collect()
    }
    /// Commits so far. Journal entries up to this number are included.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// How many transactions there ever were. Unlike the revision it grows within a batch.
    pub fn receipts(&self) -> usize {
        self.keys.len()
    }
    pub fn balance(&self, account: AccountId, currency: &CurrencyId) -> u64 {
        self.wallets.balance(Holder::Account(account), currency)
    }
    /// Newest first.
    pub fn history(&self, holder: Holder) -> impl Iterator<Item = &Receipt> {
        self.history.iter().rev().filter(move |r| {
            r.entries.iter().any(|e| {
                matches!(e, Entry::Money { from, to, .. } if *from == Some(holder) || *to == Some(holder))
            })
        })
    }
    /// Every receipt since the last archive, oldest first.
    pub fn all_receipts(&self) -> &[Receipt] {
        &self.history
    }
    pub fn receipt(&self, id: TransactionId) -> Option<&Receipt> {
        self.history
            .binary_search_by_key(&id, |r| r.id)
            .ok()
            .map(|i| &self.history[i])
    }
    /// Finds out whether a transaction happened, for example after a timeout.
    pub fn receipt_for(&self, key: &IdempotencyKey) -> Option<&Receipt> {
        self.keys.get(key).and_then(|id| self.receipt(*id))
    }
    /// Whether a transaction with this key was ever committed, even if its receipt
    /// has been archived since.
    pub fn is_used(&self, key: &IdempotencyKey) -> bool {
        self.keys.contains_key(key)
    }
    /// Number the transaction with this key has, or gets if it is committed next.
    /// Names an escrow that the same transaction opens.
    pub fn next_transaction(&self, key: &IdempotencyKey) -> ComfortResult<TransactionId> {
        match self.keys.get(key) {
            Some(id) => Ok(*id),
            None => TransactionId::new(self.keys.len() as u64 + 1)
                .ok_or_else(|| ComfortError::internal("transaction ID")),
        }
    }
    /// Removes and returns the oldest receipts, which can no longer be refunded.
    /// Pinned receipts stay, whatever their age.
    pub fn archive(&mut self, keep: usize, pins: &ReceiptPins) -> Vec<Receipt> {
        let n = self.history.len().saturating_sub(keep);
        let (kept, gone) = self.history.drain(..n).partition(|r| pins.contains(r));
        let recent = std::mem::replace(&mut self.history, kept);
        self.history.extend(recent);
        gone
    }

    /// Checks the whole transaction without changing anything.
    pub fn prepare(
        &self,
        catalog: &ItemCatalog,
        tx: TransactionBuilder,
        now: u64,
    ) -> ComfortResult<Prepared> {
        if tx.entries.is_empty() || tx.entries.len() > 64 {
            return Err(ComfortError::validation(
                "transaction must have 1 to 64 entries",
            ));
        }
        let receipt = Receipt {
            id: TransactionId::new(self.keys.len() as u64 + 1)
                .ok_or_else(|| ComfortError::internal("transaction ID"))?,
            key: tx.key,
            reason: tx.reason,
            at: now,
            entries: tx.entries,
        };
        let mut prepared = self.unchanged();
        if let Some(id) = self.keys.get(&receipt.key) {
            let original = self
                .receipt(*id)
                .filter(|r| r.entries == receipt.entries)
                .ok_or_else(|| ComfortError::conflict("transaction key was already used"))?;
            prepared.receipt = Some(original.clone());
            prepared.replayed = true;
            return Ok(prepared);
        }
        for entry in &receipt.entries {
            match entry {
                Entry::Money {
                    from,
                    to,
                    currency,
                    amount,
                } => {
                    let def = self.currencies.0.get(currency)?;
                    if *amount == 0 || from == to {
                        return Err(ComfortError::validation("invalid payment"));
                    }
                    if let (Some(Holder::Account(_)), Some(Holder::Account(_)), false) =
                        (from, to, def.transferable)
                    {
                        return Err(ComfortError::forbidden("currency cannot be transferred"));
                    }
                    let mut change = |holder: Holder, f: &dyn Fn(u64) -> ComfortResult<u64>| {
                        let value = prepared
                            .balances
                            .entry((holder, currency.clone()))
                            .or_insert_with(|| self.wallets.balance(holder, currency));
                        *value = f(*value)?;
                        if *value > def.max_balance {
                            return Err(ComfortError::limit_exceeded("balance limit reached"));
                        }
                        Ok(())
                    };
                    if let Some(h) = from {
                        change(*h, &|b| {
                            num::sub(b, *amount)
                                .map_err(|_| ComfortError::conflict("not enough money"))
                        })?;
                    }
                    if let Some(h) = to {
                        change(*h, &|b| num::add(b, *amount))?;
                    }
                    let issued = prepared
                        .issued
                        .entry(currency.clone())
                        .or_insert_with(|| self.wallets.issued(currency));
                    match (from, to) {
                        (None, _) => *issued = num::add(*issued, *amount)?,
                        (_, None) => *issued = num::sub(*issued, *amount)?,
                        _ => {}
                    }
                }
                Entry::Items {
                    from,
                    to,
                    item,
                    count,
                } => {
                    let (all, tx) = (&self.containers, &mut prepared.items);
                    match (from, to) {
                        (Some(a), Some(b)) => tx.transfer(all, catalog, *a, *b, *item, *count)?,
                        (Some(a), None) => drop(tx.remove(all, *a, *item, *count)?),
                        (None, Some(b)) => {
                            tx.add(all, catalog, *b, ItemStack::new(*item, *count))?
                        }
                        (None, None) => {
                            return Err(ComfortError::validation("invalid item movement"))
                        }
                    }
                }
            }
        }
        prepared.receipt = Some(receipt);
        prepared.issued_items = self.issue(&prepared.items)?;
        Ok(prepared)
    }

    /// Totals after the transaction created and destroyed items.
    fn issue(&self, items: &InventoryTransaction) -> ComfortResult<BTreeMap<ItemId, u64>> {
        items
            .net()
            .iter()
            .filter(|(_, n)| **n != 0)
            .map(|(item, n)| {
                self.issued_items(*item)
                    .checked_add_signed(*n)
                    .map(|total| (*item, total))
                    .ok_or_else(|| ComfortError::internal("item total out of range"))
            })
            .collect()
    }

    fn unchanged(&self) -> Prepared {
        Prepared {
            receipt: None,
            revision: self.revision,
            balances: BTreeMap::new(),
            issued: BTreeMap::new(),
            items: self.containers.begin(),
            issued_items: BTreeMap::new(),
            worlds: Vec::new(),
            created: None,
            replayed: false,
        }
    }

    /// Prepares a new empty container and returns its ID.
    pub fn prepare_container(
        &self,
        build: impl FnOnce(ContainerId) -> ComfortResult<Container>,
    ) -> ComfortResult<(ContainerId, Prepared)> {
        let created = self.containers.build(build)?;
        Ok((
            created.id(),
            Prepared {
                created: Some(created),
                ..self.unchanged()
            },
        ))
    }

    /// Prepares item movements that neither create nor destroy anything, such as
    /// sorting, equipping or dropping into a chest.
    pub fn prepare_items(&self, items: InventoryTransaction) -> ComfortResult<Prepared> {
        if items.net().values().any(|n| *n != 0) {
            return Err(ComfortError::validation(
                "creating or destroying items needs a transaction",
            ));
        }
        self.containers.check(&items)?;
        Ok(Prepared {
            items,
            ..self.unchanged()
        })
    }

    /// Prepares destroying the contents of exactly these slots. A transaction
    /// names items by kind and could take an equal stack from another slot.
    pub fn prepare_disposal(
        &self,
        key: &str,
        reason: &str,
        container: ContainerId,
        slots: &[usize],
        now: u64,
    ) -> ComfortResult<Prepared> {
        if slots.is_empty() || slots.len() > 64 {
            return Err(ComfortError::validation("dispose of 1 to 64 slots"));
        }
        let key = TransactionBuilder::new(key, reason)?.key;
        if self.keys.contains_key(&key) {
            return Err(ComfortError::conflict("transaction key was already used"));
        }
        let mut items = self.containers.begin();
        let mut entries = Vec::with_capacity(slots.len());
        for slot in slots {
            let gone = items.clear_slot(&self.containers, container, *slot)?;
            entries.push(Entry::Items {
                from: Some(container),
                to: None,
                item: gone.item,
                count: gone.count,
            });
        }
        Ok(Prepared {
            receipt: Some(Receipt {
                id: self.next_transaction(&key)?,
                key,
                reason: reason.into(),
                at: now,
                entries,
            }),
            issued_items: self.issue(&items)?,
            items,
            ..self.unchanged()
        })
    }

    /// Prepares an exchange between containers and the terrain, such as digging
    /// a block or placing one. The tile edit is the evidence, so there is no
    /// receipt, and totals stay correct.
    pub fn prepare_terrain(
        &self,
        items: InventoryTransaction,
        edit: WorldEdit,
    ) -> ComfortResult<Prepared> {
        self.containers.check(&items)?;
        Ok(Prepared {
            issued_items: self.issue(&items)?,
            items,
            worlds: vec![edit],
            ..self.unchanged()
        })
    }

    /// [`Self::prepare_terrain`] for an account that also finds money there, such as gems that
    /// lay on the ground. The edit is the evidence for the money too.
    pub fn prepare_find(
        &self,
        items: InventoryTransaction,
        edit: WorldEdit,
        (account, currency, amount): (AccountId, &CurrencyId, u64),
    ) -> ComfortResult<Prepared> {
        let mut prepared = self.prepare_terrain(items, edit)?;
        let balance = num::add(self.balance(account, currency), amount)?;
        if balance > self.currencies.0.get(currency)?.max_balance {
            return Err(ComfortError::limit_exceeded("balance limit reached"));
        }
        let issued = num::add(self.wallets.issued(currency), amount)?;
        let holder = Holder::Account(account);
        prepared
            .balances
            .insert((holder, currency.clone()), balance);
        prepared.issued.insert(currency.clone(), issued);
        Ok(prepared)
    }

    /// Publishes a prepared change and returns the receipt of a transaction.
    /// Fails without effect if anything changed since it was prepared.
    pub fn commit(&mut self, prepared: Prepared) -> ComfortResult<Option<Receipt>> {
        if prepared.replayed {
            return Ok(prepared.receipt);
        }
        if prepared.revision != self.revision {
            return Err(ComfortError::conflict("economy changed, prepare again"));
        }
        self.apply(prepared.journal())
    }

    /// Publishes a change and adds it to a batch that is stored as one journal entry. Until that entry is stored, nobody may be told about the
    /// change and nothing else may be committed.
    pub fn absorb(
        &mut self,
        batch: &mut Option<JournalEntry>,
        prepared: Prepared,
    ) -> ComfortResult<()> {
        let mut entry = prepared.journal();
        if prepared.replayed {
            return Err(ComfortError::validation("there is nothing to batch"));
        }
        if prepared.revision != self.revision {
            return Err(ComfortError::conflict("economy changed, prepare again"));
        }
        let Some(batch) = batch else {
            self.apply(entry.clone())?;
            *batch = Some(entry);
            return Ok(());
        };
        if batch.sequence != self.revision {
            return Err(ComfortError::conflict("the batch is not the latest change"));
        }
        // Entries hold resulting values, so the latest one of each kind counts.
        entry.sequence = batch.sequence;
        self.revision -= 1;
        self.apply(entry.clone())?;
        for container in entry.containers {
            match batch
                .containers
                .iter_mut()
                .find(|c| c.id() == container.id())
            {
                Some(old) => *old = container,
                None => batch.containers.push(container),
            }
        }
        for (holder, currency, amount) in entry.balances {
            match batch
                .balances
                .iter_mut()
                .find(|(h, c, _)| *h == holder && *c == currency)
            {
                Some(old) => old.2 = amount,
                None => batch.balances.push((holder, currency, amount)),
            }
        }
        match &batch.receipt {
            None => batch.receipt = entry.receipt,
            Some(_) => batch.later.extend(entry.receipt),
        }
        batch.issued.extend(entry.issued);
        batch.issued_items.extend(entry.issued_items);
        batch.worlds.extend(entry.worlds);
        Ok(())
    }

    /// Applies a stored entry during recovery. Entries must follow each other
    /// without gaps.
    pub fn replay(&mut self, entry: JournalEntry) -> ComfortResult<()> {
        self.apply(entry).map(drop)
    }

    fn apply(&mut self, entry: JournalEntry) -> ComfortResult<Option<Receipt>> {
        let mut new = BTreeSet::new();
        let follows = entry.receipt.iter().chain(&entry.later).all(|r| {
            r.id.get() == (self.keys.len() + new.len()) as u64 + 1
                && !self.keys.contains_key(&r.key)
                && new.insert(&r.key)
        });
        if entry.sequence != self.revision + 1 || !follows {
            return Err(ComfortError::storage(
                "journal entry does not follow the current state",
            ));
        }
        for container in entry.containers {
            self.containers.put(container);
        }
        for (holder, currency, amount) in entry.balances {
            self.wallets.set(holder, currency, amount);
        }
        for (currency, amount) in entry.issued {
            self.wallets.set_issued(currency, amount);
        }
        self.issued_items.extend(entry.issued_items);
        for receipt in entry.receipt.iter().chain(&entry.later) {
            self.keys.insert(receipt.key.clone(), receipt.id);
            self.history.push(receipt.clone());
        }
        self.revision = entry.sequence;
        Ok(entry.receipt)
    }

    /// [`Self::prepare`] and [`Self::commit`] without durable storage between.
    pub fn execute(
        &mut self,
        catalog: &ItemCatalog,
        tx: TransactionBuilder,
        now: u64,
    ) -> ComfortResult<Receipt> {
        let prepared = self.prepare(catalog, tx, now)?;
        self.commit(prepared)?
            .ok_or_else(|| ComfortError::internal("transaction without receipt"))
    }
    /// [`Self::prepare_container`] and [`Self::commit`].
    pub fn create_container(
        &mut self,
        build: impl FnOnce(ContainerId) -> ComfortResult<Container>,
    ) -> ComfortResult<ContainerId> {
        let (id, prepared) = self.prepare_container(build)?;
        self.commit(prepared)?;
        Ok(id)
    }

    /// Reverses a receipt at most once. Fails if the value was already spent.
    pub fn refund(
        &mut self,
        catalog: &ItemCatalog,
        id: TransactionId,
        now: u64,
    ) -> ComfortResult<Receipt> {
        let original = self
            .receipt(id)
            .ok_or_else(|| ComfortError::not_found("receipt"))?;
        if original.key.as_str().starts_with("refund:") {
            return Err(ComfortError::validation("a refund cannot be refunded"));
        }
        let mut tx = TransactionBuilder::reserved(
            &format!("refund:{}", id.get()),
            &format!("refund of {id}"),
        )?;
        tx.entries = original.entries.iter().rev().map(Entry::reversed).collect();
        self.execute(catalog, tx, now)
    }

    /// Moves money into escrow and returns the holder it is kept under.
    pub fn open_escrow(
        &mut self,
        catalog: &ItemCatalog,
        key: &str,
        from: AccountId,
        currency: &CurrencyId,
        amount: u64,
        now: u64,
    ) -> ComfortResult<Holder> {
        let next = TransactionId::new(self.keys.len() as u64 + 1)
            .ok_or_else(|| ComfortError::internal("transaction ID"))?;
        let parsed = IdempotencyKey::parse(key)?;
        let holder = Holder::Escrow(self.keys.get(&parsed).copied().unwrap_or(next));
        let tx = TransactionBuilder::new(key, "escrow")?.money(
            Some(Holder::Account(from)),
            Some(holder),
            currency,
            amount,
        );
        self.execute(catalog, tx, now)?;
        Ok(holder)
    }
    /// Pays out everything in an escrow. The empty escrow cannot pay again.
    pub fn close_escrow(
        &mut self,
        catalog: &ItemCatalog,
        escrow: Holder,
        to: AccountId,
        currency: &CurrencyId,
        now: u64,
    ) -> ComfortResult<Receipt> {
        let Holder::Escrow(id) = escrow else {
            return Err(ComfortError::validation("not an escrow"));
        };
        let amount = self.wallets.balance(escrow, currency);
        if amount == 0 {
            return Err(ComfortError::conflict("escrow is already settled"));
        }
        let key = format!("escrow:{}:{currency}", id.get());
        let tx = TransactionBuilder::reserved(&key, "escrow settlement")?.money(
            Some(escrow),
            Some(Holder::Account(to)),
            currency,
            amount,
        );
        self.execute(catalog, tx, now)
    }
}
