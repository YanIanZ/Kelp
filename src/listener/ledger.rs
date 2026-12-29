//! Durable wallets, bags and worlds built on the toolkit. Selected with
//! `KELP_QA_STORAGE=toolkit`. Uses its own store and never touches the records
//! of [`super::store::Store`].
//!
//! Every change is one journal entry, so a purchase or a dug block is either
//! complete or did not happen. Worlds and the economy are folded into snapshots
//! by [`Ledger::maintain`] and [`Ledger::close`].
mod land;
#[cfg(test)]
mod load;
mod market;
pub(super) use land::Land;

use super::{generated, shop::History, store::Bag};
use crate::base::{ComfortError, ComfortResult, CurrencyId, TilePos};
use crate::economy::{
    Bundle, Currency, CurrencyRegistry, Economy, Entry, Holder, JournalEntry, Prepared,
    TransactionBuilder,
};
use crate::gameplay::Offer;
use crate::integrations::comfort_world;
use crate::inventory::{Container, ContainerKind, ItemStack};
use crate::items::{ItemBuilder, ItemCatalog};
use crate::permissions::WorldAction;
use crate::social::{Moderation, Relations};
use crate::storage::{Recovered, Repository, StoredAuction, Version};
use crate::worlds::{Authority, World};
use comfort::prelude::{
    AccountId, EngineState, IdempotencyKey, ItemId, KeyValueStore, TileCell, WalStorage, WorldId,
};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use tokio::runtime::Handle;
use tokio::sync::{oneshot, Mutex, MutexGuard};
use tokio::task::JoinHandle;

pub(super) const CAPACITY: u32 = 200;
const ALLOWANCE: u64 = 100;
const SAVE_INTERVAL_MS: u64 = 5_000;
/// Commits between snapshots of the economy.
const SNAPSHOT_EVERY: u64 = 64;
/// Most entries deleted per step, because each deletion is synced to disk.
const TRIM: u64 = 8;
/// A log below this size is left alone while running.
const LOG_BYTES: u64 = 16 * 1024 * 1024;
/// Edits in one journal entry. A step rarely has more than one per player.
const MAX_BATCH: usize = 256;
const MAX_WORLDS: usize = 256;
const DAILY: &str = "daily deal ";

enum Backend {
    Wal(Box<WalStorage>),
    #[cfg(feature = "postgres")]
    Postgres(comfort::adapters::postgres::PostgresStorage),
    #[cfg(test)]
    Faulty(Box<tests::Faulty>),
}

impl Backend {
    fn kv(&self) -> &dyn KeyValueStore {
        match self {
            Self::Wal(store) => store.as_ref(),
            #[cfg(feature = "postgres")]
            Self::Postgres(store) => store,
            #[cfg(test)]
            Self::Faulty(store) => store.as_ref(),
        }
    }
}

/// Optional behavior. Everything off is what earlier builds did.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Options {
    /// Owners decide who changes their worlds.
    pub enforce: bool,
    /// Auctions, offers and trades.
    pub market: bool,
    /// Additional terrain in worlds generated from now on.
    pub features: bool,
}

struct Live {
    world: World,
    version: Version,
    saved: u64,
}

type Task<T> = JoinHandle<ComfortResult<T>>;

/// A batch that is being written while the simulation goes on.
struct Flight {
    ticket: u64,
    entry: JournalEntry,
    task: Task<()>,
}

/// Upkeep that is being written while the simulation goes on. It works on copies.
enum Chore {
    World {
        id: WorldId,
        revision: u64,
        /// A complete snapshot instead of a delta.
        full: bool,
        task: Task<Version>,
    },
    Economy {
        revision: u64,
        task: Task<()>,
    },
    Trim(Task<u64>),
    Shrink(Task<Option<u64>>),
}
impl Chore {
    fn is_finished(&self) -> bool {
        match self {
            Self::World { task, .. } => task.is_finished(),
            Self::Economy { task, .. } => task.is_finished(),
            Self::Trim(task) => task.is_finished(),
            Self::Shrink(task) => task.is_finished(),
        }
    }
}

/// Waits for a task. It stays in place if the caller is cancelled.
async fn outcome<T>(task: &mut Task<T>) -> ComfortResult<T> {
    task.await
        .unwrap_or_else(|_| Err(ComfortError::storage("storage task ended early")))
}

/// Worlds still to be saved, one after another.
struct Round {
    /// Every edit up to here is in a stored world once the round is complete.
    from: u64,
    worlds: Vec<WorldId>,
}

struct State {
    economy: Economy,
    /// Changes in memory that nobody has begun to store. Everything except
    /// the functions ending in `_later` and [`Ledger::bag`] stores them first, see
    /// [`Ledger::settled`].
    batch: Option<JournalEntry>,
    /// The batch before that. At most one is being written.
    flight: Option<Flight>,
    chore: Option<Chore>,
    /// Changes in the current batch.
    batched: usize,
    /// Number of the current batch.
    ticket: u64,
    /// Batches that were taken back since the last [`Ledger::progress`].
    lost: Vec<u64>,
    round: Option<Round>,
    trim_to: u64,
    trimmed: u64,
    /// Size of the log after it was last compacted.
    compacted: u64,
    worlds: BTreeMap<WorldId, Live>,
    auctions: BTreeMap<String, StoredAuction>,
    offers: BTreeMap<String, Offer>,
    offers_version: Version,
    snapshot: u64,
    next_save: u64,
    next_market: u64,
    /// The store disagrees with memory. Only a restart can resolve that.
    failed: bool,
}

pub(super) struct Ledger {
    /// Shared with the tasks that write. The store locks itself while it waits
    /// for the disk, so a simulation step must not even read from it.
    backend: Arc<Backend>,
    catalog: ItemCatalog,
    options: Options,
    state: Mutex<State>,
}

/// A pack from Kelp Supply at the price that was shown.
pub(super) struct Order<'a> {
    pub key: &'a str,
    /// Identifies the page the offer was on. One page sells one pack.
    pub page: u64,
    pub dirt: u32,
    pub rock: u32,
    pub cost: u64,
    /// Day of a daily deal, which each account can claim once.
    pub day: Option<u32>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Purchase {
    Done {
        credits: i32,
        history: History,
        bag: Bag,
    },
    Poor,
    Full,
    Claimed,
}

fn item(id: u64) -> ItemId {
    ItemId::new(id).expect("nonzero")
}
fn credit() -> CurrencyId {
    CurrencyId::parse("credit").expect("valid slug")
}
fn currencies(transferable: bool) -> ComfortResult<CurrencyRegistry> {
    let mut all = CurrencyRegistry::default();
    all.register(Currency {
        id: credit(),
        name: "Test credit".into(),
        symbol: "C".into(),
        decimals: 0,
        max_balance: 1_000_000,
        transferable,
    })?;
    Ok(all)
}
/// The four items the live listener supports.
pub(crate) fn catalog() -> ComfortResult<ItemCatalog> {
    let block = |id, slug, name| {
        ItemBuilder::new(id, slug, name)
            .solid_block(1)
            .stack(CAPACITY as u16)
            .build()
    };
    let tool = |id, slug, name| {
        ItemBuilder::new(id, slug, name)
            .stack(1)
            .untradable()
            .build()
    };
    ItemCatalog::new([
        block(2, "dirt", "Dirt")?,
        block(10, "rock", "Rock")?,
        tool(18, "fist", "Fist")?,
        tool(32, "wrench", "Wrench")?,
    ])
    .map_err(|issues| ComfortError::internal(format!("live catalog: {issues:?}")))
}
pub(super) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| t.as_millis() as u64)
}

fn contents(container: &Container) -> ComfortResult<Bag> {
    let mut totals: BTreeMap<u16, u16> = BTreeMap::new();
    for stack in container.stacks() {
        let n = totals
            .entry(crate::base::num::convert(stack.item.get())?)
            .or_default();
        *n += crate::base::num::convert::<_, u16>(stack.count)?;
    }
    Ok(totals.into_iter().collect())
}

/// Rebuilds the purchase list from receipts, so it cannot disagree with them.
fn history(economy: &Economy, account: AccountId) -> History {
    let holder = Holder::Account(account);
    let mut balance = economy.balance(account, &credit());
    let mut out = History::default();
    let mut rows = Vec::new();
    for receipt in economy.history(holder) {
        let (mut cost, mut dirt, mut rock) = (0, 0, 0);
        for entry in &receipt.entries {
            match entry {
                Entry::Money {
                    from: Some(h),
                    amount,
                    ..
                } if *h == holder => cost += amount,
                Entry::Money {
                    to: Some(h),
                    amount,
                    ..
                } if *h == holder => balance = balance.saturating_sub(*amount),
                Entry::Items {
                    to: Some(_),
                    item,
                    count,
                    ..
                } if item.get() == 2 => dirt += count,
                Entry::Items {
                    to: Some(_),
                    item,
                    count,
                    ..
                } if item.get() == 10 => rock += count,
                _ => {}
            }
        }
        if let Some(day) = receipt.reason.strip_prefix(DAILY) {
            out.last_daily = out.last_daily.max(day.parse().unwrap_or(0));
        }
        // Other payments, such as bids, only matter for the running balance.
        if !receipt.reason.starts_with("supply ") && !receipt.reason.starts_with(DAILY) {
            balance += cost;
        } else if cost > 0 {
            let small = |n: u64| u8::try_from(n).unwrap_or(u8::MAX);
            rows.push([
                small(dirt.into()),
                small(rock.into()),
                small(cost),
                small(balance),
            ]);
            balance += cost;
        }
    }
    for (row, value) in out.rows.iter_mut().zip(rows) {
        *row = value;
    }
    out
}

impl Ledger {
    /// Opens the store beside the accounts, or in the configured database.
    pub async fn open(root: &Path, options: Options) -> super::Result<Self> {
        Ok(Self::start(Self::connect(root).await?, options).await?)
    }
    /// Sanctions of an existing store, without starting its economy or worlds.
    pub async fn stored_moderation(root: &Path) -> super::Result<Moderation> {
        let backend = Self::connect(root).await?;
        let (found, _) = Repository::new(backend.kv()).load_moderation().await?;
        Ok(found)
    }

    async fn connect(root: &Path) -> super::Result<Backend> {
        Ok(match std::env::var("KELP_PG_SOCKET") {
            Err(_) => Backend::Wal(Box::new(WalStorage::open_wal(root.join("ledger.wal"))?)),
            #[cfg(not(feature = "postgres"))]
            Ok(_) => return Err("KELP_PG_SOCKET requires the postgres feature".into()),
            #[cfg(feature = "postgres")]
            Ok(socket) => {
                use comfort::adapters::postgres::{PostgresConfig, PostgresStorage};
                let user = std::env::var("PGUSER")?;
                if [&socket, &user]
                    .iter()
                    .any(|s| s.contains([' ', '\'', '\\']))
                {
                    return Err("unsupported PostgreSQL socket or user".into());
                }
                Backend::Postgres(
                    PostgresStorage::connect_and_migrate(PostgresConfig {
                        connection_url: format!(
                            "host={socket} user={user} dbname=kelp_qa sslmode=disable"
                        ),
                        max_concurrency: 4,
                        query_timeout_ms: 2_000,
                    })
                    .await?,
                )
            }
        })
    }

    async fn start(backend: Backend, options: Options) -> ComfortResult<Self> {
        let ledger = Self {
            backend: Arc::new(backend),
            catalog: catalog()?,
            options,
            state: Mutex::new(State {
                economy: Economy::default(),
                batch: None,
                flight: None,
                chore: None,
                batched: 0,
                ticket: 0,
                lost: Vec::new(),
                round: None,
                trim_to: 0,
                trimmed: 0,
                compacted: 0,
                worlds: BTreeMap::new(),
                auctions: BTreeMap::new(),
                offers: BTreeMap::new(),
                offers_version: Version::NEW,
                snapshot: 0,
                next_save: 0,
                next_market: 0,
                failed: false,
            }),
        };
        {
            let mut guard = ledger.state.lock().await;
            let state = &mut *guard;
            let recovered = ledger.recover().await?;
            // Bring every world up to date first. Then the journal can be folded.
            let repo = ledger.repo();
            for id in repo.list_worlds(MAX_WORLDS).await? {
                let live = ledger.read(&recovered, &id).await?;
                state.worlds.insert(id, live);
            }
            if let Some(id) = recovered
                .edits
                .keys()
                .find(|id| !state.worlds.contains_key(*id))
            {
                return Err(ComfortError::storage(format!("world {id} is missing")));
            }
            // Loads the economy again, now together with everything on sale.
            ledger.resync(state).await?;
            // Goods set aside by a sale that was never listed.
            for account in Self::waiting(state) {
                ledger.collect(state, account).await?;
            }
            ledger.fold(state).await?;
        }
        ledger.compact()?;
        Ok(ledger)
    }

    fn kv(&self) -> &dyn KeyValueStore {
        self.backend.kv()
    }
    fn repo(&self) -> Repository<'_> {
        Repository::new(self.kv())
    }
    async fn recover(&self) -> ComfortResult<Recovered> {
        let currencies = currencies(self.options.market)?;
        self.repo().recover(currencies, &self.catalog).await
    }
    fn compact(&self) -> ComfortResult<()> {
        match &*self.backend {
            Backend::Wal(store) => store.compact().map(drop),
            #[cfg(feature = "postgres")]
            Backend::Postgres(_) => Ok(()),
            #[cfg(test)]
            Backend::Faulty(_) => Ok(()),
        }
    }

    /// Runs storage work on a thread that may wait for the disk.
    fn background<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Handle, &Backend) -> ComfortResult<T> + Send + 'static,
    ) -> Task<T> {
        let (runtime, backend) = (Handle::current(), self.backend.clone());
        tokio::task::spawn_blocking(move || work(&runtime, &backend))
    }

    async fn read(&self, recovered: &Recovered, id: &WorldId) -> ComfortResult<Live> {
        let (mut world, version) = self
            .repo()
            .load_world(id)
            .await?
            .ok_or_else(|| ComfortError::not_found("stored world"))?;
        let saved = world.revision();
        recovered.replay(&mut world)?;
        Ok(Live {
            world,
            version,
            saved,
        })
    }

    /// The state with every edit stored or taken back and no work in progress.
    async fn settled(&self) -> MutexGuard<'_, State> {
        let mut state = self.state.lock().await;
        // The players concerned learn of a failure from `progress`, and upkeep
        // is repeated in the next round.
        let _ = self.settle_all(&mut state).await;
        state
    }

    async fn settle_all(&self, state: &mut State) -> ComfortResult<()> {
        let _ = self.finish_chore(state).await;
        self.finish_flight(state).await?;
        if self.launch(state).is_some() {
            self.finish_flight(state).await?;
        }
        Ok(())
    }

    /// Begins to store the current batch. The receiver hears of its success.
    fn launch(&self, state: &mut State) -> Option<oneshot::Receiver<()>> {
        debug_assert!(state.flight.is_none());
        let entry = state.batch.take()?;
        let ticket = state.ticket;
        state.ticket += 1;
        state.batched = 0;
        let (stored, after) = oneshot::channel();
        let copy = entry.clone();
        let task = self.background(move |runtime, backend| {
            runtime.block_on(Repository::new(backend.kv()).append(&copy))?;
            let _ = stored.send(());
            Ok(())
        });
        state.flight = Some(Flight {
            ticket,
            entry,
            task,
        });
        Some(after)
    }

    /// Waits for the batch that is being written. If it was not stored, takes it
    /// back together with the edits made on top of it.
    async fn finish_flight(&self, state: &mut State) -> ComfortResult<()> {
        let Some(flight) = &mut state.flight else {
            return Ok(());
        };
        let result = outcome(&mut flight.task).await;
        let Some(Flight { ticket, entry, .. }) = state.flight.take() else {
            unreachable!("still in place")
        };
        let Err(error) = result else {
            return Ok(());
        };
        // Upkeep must not change the store while it is read again.
        let _ = self.finish_chore(state).await;
        let later = state.batch.as_ref().map_or(&[][..], |b| &b.worlds);
        let restored = async {
            let r = self.recover().await?;
            if r.last.as_ref() == Some(&entry) {
                return Ok(None);
            }
            if r.economy.revision() != entry.sequence - 1 {
                return Err(ComfortError::storage("journal does not match"));
            }
            let mut worlds = BTreeMap::new();
            for edit in entry.worlds.iter().chain(later) {
                if !worlds.contains_key(&edit.world) {
                    worlds.insert(edit.world.clone(), self.read(&r, &edit.world).await?);
                }
            }
            Ok(Some((r.economy, worlds)))
        };
        match restored.await {
            Ok(None) => return Ok(()),
            Ok(Some((economy, worlds))) => {
                state.economy = economy;
                state.worlds.extend(worlds);
            }
            Err(_) => state.failed = true,
        }
        // Its bounds may count edits that no longer exist.
        state.round = None;
        state.lost.push(ticket);
        if state.batch.take().is_some() {
            state.lost.push(state.ticket);
            state.ticket += 1;
            state.batched = 0;
        }
        Err(error)
    }

    /// Which edits are decided by now. Never waits for the disk. All with a number
    /// below the first value are stored, except those of the listed batches.
    pub async fn progress(&self) -> (u64, Vec<u64>) {
        let mut state = self.state.lock().await;
        if state.flight.as_ref().is_some_and(|f| f.task.is_finished()) {
            // Only a failure makes this read the store again.
            let _ = self.finish_flight(&mut state).await;
        }
        let decided = state.flight.as_ref().map_or(state.ticket, |f| f.ticket);
        (decided, std::mem::take(&mut state.lost))
    }

    /// Stores everything done with the functions ending in `_later`, waits for that and returns
    /// the numbers of batches that did not make it.
    #[cfg(test)]
    pub async fn store_edits(&self) -> Vec<u64> {
        std::mem::take(&mut self.settled().await.lost)
    }

    /// Stores and publishes a change. If the store fails, finds out whether the
    /// change was stored anyway, because the caller must not guess.
    async fn commit(&self, state: &mut State, prepared: Prepared) -> ComfortResult<()> {
        if state.failed {
            return Err(ComfortError::storage("ledger needs a restart"));
        }
        // Changes prepared on top of edits that are taken back are void as well.
        self.settle_all(state).await?;
        let attempted = prepared.journal();
        let Err(error) = self.repo().commit(&mut state.economy, prepared).await else {
            return Ok(());
        };
        let before = attempted.sequence - 1;
        match self.recover().await {
            Ok(r) if r.last.as_ref() == Some(&attempted) => {
                state.economy = r.economy;
                Ok(())
            }
            Ok(r) if r.economy.revision() == before => Err(error),
            _ => {
                state.failed = true;
                Err(error)
            }
        }
    }

    /// Publishes a change and stores it with the current batch. Whoever asked may
    /// hear of it once [`Self::progress`] says that the returned batch was stored.
    fn absorb(&self, state: &mut State, prepared: Prepared) -> ComfortResult<u64> {
        if state.failed {
            return Err(ComfortError::storage("ledger needs a restart"));
        }
        state.economy.absorb(&mut state.batch, prepared)?;
        state.batched += 1;
        Ok(state.ticket)
    }
    /// Makes room in the batch. Only a full one has to wait for the disk.
    async fn room(&self, state: &mut State) -> ComfortResult<()> {
        if state.batch.is_some() && state.batched >= MAX_BATCH {
            self.settle_all(state).await?;
        }
        Ok(())
    }

    /// [`Self::open_bag`] for changes that are stored one by one.
    async fn bag_of(
        &self,
        state: &mut State,
        account: AccountId,
    ) -> ComfortResult<crate::base::ContainerId> {
        let bag = self.open_bag(state, account)?;
        if state.batch.is_some() {
            self.settle_all(state).await?;
        }
        Ok(bag)
    }

    /// Creates the bag and the starting allowance on first use, as part of the
    /// current batch. If that is lost, the next use creates the same again.
    fn open_bag(
        &self,
        state: &mut State,
        account: AccountId,
    ) -> ComfortResult<crate::base::ContainerId> {
        let find = |e: &Economy| {
            e.containers()
                .owned_by(account)
                .find(|c| c.kind() == ContainerKind::Backpack)
                .map(Container::id)
        };
        let bag = match find(&state.economy) {
            Some(bag) => bag,
            None => {
                let (bag, prepared) = state.economy.prepare_container(|id| {
                    Ok(Container::new(id, ContainerKind::Backpack, 4)?.owned_by(account))
                })?;
                self.absorb(state, prepared)?;
                bag
            }
        };
        let key = format!("supply:allowance:{}", account.get());
        if state
            .economy
            .receipt_for(&IdempotencyKey::parse(&key)?)
            .is_none()
        {
            let start = Bundle::default()
                .money(&credit(), ALLOWANCE)
                .item(item(18), 1)
                .item(item(32), 1);
            let tx = TransactionBuilder::new(&key, "allowance")?.reward(account, bag, &start);
            let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
            self.absorb(state, prepared)?;
        }
        Ok(bag)
    }

    fn view(&self, state: &State, account: AccountId) -> ComfortResult<(Bag, i32, History)> {
        let bag = state
            .economy
            .containers()
            .owned_by(account)
            .find(|c| c.kind() == ContainerKind::Backpack)
            .ok_or_else(|| ComfortError::not_found("bag"))?;
        Ok((
            contents(bag)?,
            crate::base::num::convert(state.economy.balance(account, &credit()))?,
            history(&state.economy, account),
        ))
    }

    /// Same contract as [`super::store::Store::bag`], except that it includes changes
    /// that are not stored yet. Never waits for the disk.
    pub async fn bag(&self, account: AccountId) -> ComfortResult<(Bag, i32, History)> {
        let mut state = self.state.lock().await;
        self.open_bag(&mut state, account)?;
        self.view(&state, account)
    }

    /// [`Self::purchase_later`] and [`Self::store_edits`].
    #[cfg(test)]
    pub async fn purchase(&self, account: AccountId, order: Order<'_>) -> ComfortResult<Purchase> {
        let (result, ticket) = self.purchase_later(account, order).await?;
        self.stored(ticket).await.map(|()| result)
    }

    /// Repeating an order repeats its result, not the purchase. The buyer may be told
    /// once the returned batch is stored, or right away if there is none.
    pub async fn purchase_later(
        &self,
        account: AccountId,
        order: Order<'_>,
    ) -> ComfortResult<(Purchase, Option<u64>)> {
        let mut state = self.state.lock().await;
        self.room(&mut state).await?;
        let bag = self.open_bag(&mut state, account)?;
        let mut ticket = None;
        let id = account.get();
        let (key, reason) = match order.day {
            Some(day) => (format!("supply:daily:{id}:{day}"), format!("{DAILY}{day}")),
            None => (
                format!("supply:{id}:{:016x}", order.page),
                format!("supply {}", order.key),
            ),
        };
        if let Some(receipt) = state.economy.receipt_for(&IdempotencyKey::parse(&key)?) {
            if order.day.is_some() || receipt.reason != reason {
                return Ok((Purchase::Claimed, None));
            }
            // What is repeated may itself not be stored yet.
            self.settle_all(&mut state).await?;
        } else {
            if state.economy.balance(account, &credit()) < order.cost {
                return Ok((Purchase::Poor, None));
            }
            let mut pack = Bundle::default();
            for (block, n) in [(2, order.dirt), (10, order.rock)] {
                if n > 0 {
                    pack = pack.item(item(block), n);
                }
            }
            let held = state.economy.containers().get(bag)?;
            let fits = |(block, n): (&ItemId, &u32)| {
                held.count(*block) + u64::from(*n) <= u64::from(CAPACITY)
            };
            if !pack.items.iter().all(fits) {
                return Ok((Purchase::Full, None));
            }
            let tx = TransactionBuilder::new(&key, &reason)?
                .withdraw(account, &credit(), order.cost)
                .reward(account, bag, &pack);
            let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
            ticket = Some(self.absorb(&mut state, prepared)?);
        }
        let (bag, credits, history) = self.view(&state, account)?;
        let done = Purchase::Done {
            credits,
            history,
            bag,
        };
        Ok((done, ticket))
    }

    /// Stores everything and tells whether this batch made it.
    #[cfg(test)]
    async fn stored(&self, ticket: Option<u64>) -> ComfortResult<()> {
        let lost = self.store_edits().await;
        match ticket.is_some_and(|t| lost.contains(&t)) {
            true => Err(ComfortError::storage("change was not stored")),
            false => Ok(()),
        }
    }

    /// [`Self::edit_later`] and [`Self::store_edits`].
    #[cfg(test)]
    pub async fn edit(
        &self,
        account: AccountId,
        id: &WorldId,
        (x, y): (u32, u32),
        replacement: TileCell,
        after: &Bag,
    ) -> ComfortResult<()> {
        let ticket = self
            .edit_later(account, id, (x, y), replacement, after)
            .await?;
        self.stored(Some(ticket)).await
    }

    /// Exchanges one block between a bag and a world. `after` is the bag the
    /// caller expects, so the engine's copy cannot drift from this one.
    ///
    /// Nobody may be told about the edit until [`Self::progress`] says that the
    /// batch with the returned number was stored.
    pub async fn edit_later(
        &self,
        account: AccountId,
        id: &WorldId,
        (x, y): (u32, u32),
        replacement: TileCell,
        after: &Bag,
    ) -> ComfortResult<u64> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        self.room(state).await?;
        let bag = self.open_bag(state, account)?;
        let world = &state
            .worlds
            .get(id)
            .ok_or_else(|| ComfortError::not_found("live world"))?
            .world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        let old = world
            .tile(p)
            .ok_or_else(|| ComfortError::validation("tile outside the world"))?;
        let new = comfort_world::tile(replacement)?;
        if self.options.enforce {
            if !old.is_open() {
                world.check_action(account, WorldAction::Break, Some(p))?;
            }
            if !new.is_open() {
                world.check_action(account, WorldAction::Place, Some(p))?;
            }
            if old.is_open() && new.is_open() {
                world.check_action(account, WorldAction::ModifyObjects, Some(p))?;
            }
        }
        let containers = state.economy.containers();
        let mut items = containers.begin();
        if !old.is_open() {
            let stack = ItemStack::new(item(old.fg.0.into()), 1);
            items.add(containers, &self.catalog, bag, stack)?;
        }
        if !new.is_open() {
            items.remove(containers, bag, item(new.fg.0.into()), 1)?;
        }
        if contents(items.view(containers, bag)?)? != *after {
            return Err(ComfortError::conflict("bag is out of date"));
        }
        let mut tx = world.begin(1);
        tx.set(world, p, new)?;
        // The caller has checked reach, protection and occupancy.
        let edit = world.stage(&tx, Authority::Server)?;
        let prepared = state.economy.prepare_terrain(items, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).expect("checked above");
        live.world.apply_edit(&edit)?;
        Ok(ticket)
    }
    /// What is in a tile, for undoing an edit elsewhere.
    pub async fn tile(&self, id: &WorldId, (x, y): (u32, u32)) -> Option<TileCell> {
        let state = self.settled().await;
        let p = TilePos::new(x.try_into().ok()?, y.try_into().ok()?);
        let tile = state.worlds.get(id)?.world.tile(p)?;
        Some(comfort_world::cell(tile))
    }

    /// Makes a world available to the engine, generating it on the first visit.
    /// The first visitor of a private world becomes its owner. Only that visit
    /// waits for the disk, because a world without a snapshot cannot be recovered.
    pub async fn enter(
        &self,
        engine: &mut EngineState,
        id: &WorldId,
        owner: Option<AccountId>,
    ) -> ComfortResult<()> {
        if engine.worlds.contains_key(id) {
            return Ok(());
        }
        let mut state = self.state.lock().await;
        if !state.worlds.contains_key(id) {
            drop(state);
            state = self.settled().await;
            if state.worlds.len() >= MAX_WORLDS {
                return Err(ComfortError::limit_exceeded("too many worlds"));
            }
            let c = &engine.config.world;
            let side = |chunks: u16| u32::from(chunks) * u32::from(c.chunk_size);
            let mut world = generated::make(
                id,
                side(c.default_width_chunks),
                side(c.default_height_chunks),
                self.options.features,
            )?;
            if let Some(owner) = owner {
                world.claim(owner)?;
            }
            let version = self.repo().save_world(&world, Version::NEW).await?;
            world.mark_saved();
            let saved = world.revision();
            state.worlds.insert(
                id.clone(),
                Live {
                    world,
                    version,
                    saved,
                },
            );
        }
        let published = comfort_world::publish(&state.worlds[id].world, engine);
        if published.is_err() {
            engine.worlds.remove(id);
        }
        published
    }

    /// Owned worlds, for the world menu after a restart.
    pub async fn owners(&self) -> Vec<(WorldId, AccountId)> {
        let state = self.settled().await;
        let owner = |(id, l): (&WorldId, &Live)| Some((id.clone(), l.world.access().owner()?));
        state.worlds.iter().filter_map(owner).collect()
    }

    pub async fn relations(&self) -> ComfortResult<(Relations, Version)> {
        self.repo().load_relations().await
    }
    pub async fn moderation(&self) -> ComfortResult<(Moderation, Version)> {
        self.repo().load_moderation().await
    }
    pub async fn save_moderation(
        &self,
        moderation: &Moderation,
        version: Version,
    ) -> ComfortResult<Version> {
        self.repo().save_moderation(moderation, version).await
    }
    pub async fn save_relations(
        &self,
        relations: &Relations,
        version: Version,
    ) -> ComfortResult<Version> {
        self.repo().save_relations(relations, version).await
    }

    async fn save(&self, live: &mut Live) -> ComfortResult<()> {
        let revision = live.world.revision();
        if revision == live.saved {
            return Ok(());
        }
        let full = needs_snapshot(&live.world);
        live.version = store_world(&self.repo(), &live.world, live.version, full).await?;
        if full {
            live.world.mark_saved();
        }
        live.saved = revision;
        Ok(())
    }

    async fn fold(&self, state: &mut State) -> ComfortResult<()> {
        for live in state.worlds.values_mut() {
            self.save(live).await?;
        }
        if state.snapshot != state.economy.revision() {
            self.repo().snapshot_economy(&state.economy).await?;
            state.snapshot = state.economy.revision();
        }
        while self.repo().trim_journal(256).await? > 0 {}
        (state.trim_to, state.trimmed) = (state.snapshot, state.snapshot);
        Ok(())
    }

    /// Call it with every step. Begins to store the edits made since the last call
    /// and does a small part of the upkeep, which saves changed worlds every few
    /// seconds. Never waits for the disk. Fails if earlier upkeep did.
    pub async fn work(&self, now: u64) -> ComfortResult<()> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        let mut result = Ok(());
        if state.chore.as_ref().is_some_and(Chore::is_finished) {
            result = self.finish_chore(state).await;
        }
        if state.flight.as_ref().is_some_and(|f| f.task.is_finished()) {
            let _ = self.finish_flight(state).await;
        }
        // Edits wait while the previous ones are being written.
        if state.flight.is_none() {
            let after = self.launch(state);
            if state.chore.is_none() && !state.failed {
                self.upkeep(state, now, after);
            }
        }
        result
    }

    /// Begins the next piece of upkeep. Memory includes the batch that is being
    /// written, so copies of it may only be stored `after` that batch.
    fn upkeep(&self, state: &mut State, now: u64, after: Option<oneshot::Receiver<()>>) {
        let ready = move || match after.map(oneshot::Receiver::blocking_recv) {
            Some(Err(_)) => Err(ComfortError::storage("the edits were not stored")),
            _ => Ok(()),
        };
        if let Some(round) = &mut state.round {
            while let Some(id) = round.worlds.pop() {
                let live = state.worlds.get_mut(&id);
                let Some(live) = live.filter(|l| l.saved != l.world.revision()) else {
                    continue;
                };
                let (copy, version) = (live.world.clone(), live.version);
                let (revision, full) = (copy.revision(), needs_snapshot(&copy));
                if full {
                    // Edits from now on count from this snapshot.
                    live.world.mark_saved();
                }
                let task = self.background(move |runtime, backend| {
                    ready()?;
                    let repo = Repository::new(backend.kv());
                    runtime.block_on(store_world(&repo, &copy, version, full))
                });
                state.chore = Some(Chore::World {
                    id,
                    revision,
                    full,
                    task,
                });
                return;
            }
            if state.economy.revision() - state.snapshot >= SNAPSHOT_EVERY {
                let copy = state.economy.clone();
                let revision = copy.revision();
                let task = self.background(move |runtime, backend| {
                    ready()?;
                    runtime.block_on(Repository::new(backend.kv()).snapshot_economy(&copy))
                });
                state.chore = Some(Chore::Economy { revision, task });
                return;
            }
            state.trim_to = round.from.min(state.snapshot);
            state.round = None;
            let compacted = state.compacted;
            state.chore =
                Some(Chore::Shrink(self.background(move |_, backend| {
                    shrink(backend, compacted, LOG_BYTES)
                })));
            return;
        }
        if now >= state.next_save {
            state.next_save = now + SAVE_INTERVAL_MS;
            let changed =
                |(id, l): (&WorldId, &Live)| (l.saved != l.world.revision()).then(|| id.clone());
            state.round = Some(Round {
                from: state.economy.revision(),
                worlds: state.worlds.iter().filter_map(changed).collect(),
            });
            return;
        }
        let left = state.trim_to.saturating_sub(state.trimmed);
        if left > 0 {
            // Keeps up with any load, because more is deleted when more is left.
            let (limit, to) = ((left / 50).clamp(1, TRIM) as usize, state.trim_to);
            state.chore = Some(Chore::Trim(self.background(move |runtime, backend| {
                let repo = Repository::new(backend.kv());
                Ok(runtime.block_on(repo.trim_journal_to(limit, to))? as u64)
            })));
        }
    }

    /// Waits for the current piece of upkeep and notes its result. After an error
    /// the next round starts over, without deleting anything.
    async fn finish_chore(&self, state: &mut State) -> ComfortResult<()> {
        let Some(chore) = &mut state.chore else {
            return Ok(());
        };
        let result = match chore {
            Chore::World {
                id,
                revision,
                full,
                task,
            } => {
                let result = outcome(task).await;
                if let Some(live) = state.worlds.get_mut(id) {
                    match &result {
                        Ok(version) => (live.version, live.saved) = (*version, *revision),
                        Err(_) if *full => live.world.mark_unsaved(),
                        Err(_) => {}
                    }
                }
                result.map(drop)
            }
            Chore::Economy { revision, task } => {
                let result = outcome(task).await;
                if result.is_ok() {
                    state.snapshot = *revision;
                }
                result
            }
            Chore::Trim(task) => outcome(task).await.map(|deleted| {
                state.trimmed = match deleted {
                    0 => state.trim_to,
                    n => state.trimmed + n,
                };
            }),
            Chore::Shrink(task) => outcome(task)
                .await
                .map(|size| state.compacted = size.unwrap_or(state.compacted)),
        };
        state.chore = None;
        if result.is_err() {
            state.round = None;
        }
        result
    }

    /// [`Self::work`] that waits until its work is done.
    #[cfg(test)]
    pub async fn maintain(&self, now: u64) -> ComfortResult<()> {
        self.work(now).await?;
        let mut state = self.state.lock().await;
        self.finish_chore(&mut state).await?;
        self.finish_flight(&mut state).await
    }

    /// Folds everything on shutdown. Skipping it loses nothing but time.
    pub async fn close(&self) -> ComfortResult<()> {
        let mut state = self.settled().await;
        if state.failed {
            return Err(ComfortError::storage("ledger was not folded"));
        }
        self.fold(&mut state).await?;
        self.compact()
    }
}

/// Whether so much changed that a delta is not worth it.
fn needs_snapshot(world: &World) -> bool {
    let grid = world.grid();
    let dirty: u64 = grid.dirty_regions().map(|r| r.area()).sum();
    dirty * 3 > u64::from(grid.dimensions().area())
}

async fn store_world(
    repo: &Repository<'_>,
    world: &World,
    version: Version,
    full: bool,
) -> ComfortResult<Version> {
    if !full {
        repo.save_world_delta(world).await?;
        return Ok(version);
    }
    let error = match repo.save_world(world, version).await {
        Ok(version) => return Ok(version),
        Err(error) => error,
    };
    // Without the new version, no later snapshot of this world could be stored.
    match repo.load_world(world.id()).await {
        Ok(Some((found, new))) if new != version && found.revision() == world.revision() => Ok(new),
        _ => Err(error),
    }
}

/// Compacts a log that is larger than `least` and four times its size after the
/// last time, and returns the new size.
fn shrink(backend: &Backend, compacted: u64, least: u64) -> ComfortResult<Option<u64>> {
    match backend {
        Backend::Wal(store) if store.wal_bytes() > least.max(compacted.saturating_mul(4)) => {
            store.compact().map(Some)
        }
        _ => Ok(None),
    }
}

/// Audits a copy of a log file, so a running server is never disturbed.
pub(crate) async fn inspect(path: &Path) -> ComfortResult<String> {
    use std::fmt::Write;
    let io = |e: std::io::Error| ComfortError::storage(e.to_string());
    let bytes = std::fs::read(path).map_err(io)?;
    let dir = std::env::temp_dir().join(format!(
        "kelp-ledger-{:016x}",
        crate::accounts::random_id()?.get()
    ));
    std::fs::DirBuilder::new().create(&dir).map_err(io)?;
    let result = async {
        std::fs::write(dir.join("copy.wal"), bytes).map_err(io)?;
        let ledger = Ledger::start(
            Backend::Wal(Box::new(WalStorage::open_wal(dir.join("copy.wal"))?)),
            Options::default(),
        )
        .await?;
        let state = ledger.state.lock().await;
        let e = &state.economy;
        // Recovery has already failed if either total did not match.
        let mut out = format!(
            "revision {}, credits issued {}, reconciled\n",
            e.revision(),
            e.wallets().issued(&credit())
        );
        for c in e.containers().iter() {
            let owner = c.owner().map_or(0, AccountId::get);
            let credits = c.owner().map_or(0, |a| e.balance(a, &credit()));
            let _ = writeln!(
                out,
                "account {owner}: {credits} credits, bag {:?}",
                contents(c)?
            );
        }
        for (id, l) in &state.worlds {
            let owner = l.world.access().owner().map_or(0, AccountId::get);
            let _ = writeln!(
                out,
                "world {id}: revision {}, owner {owner}, terrain {:016x}",
                l.world.revision(),
                l.world.terrain_hash()
            );
            for r in l.world.audit() {
                let _ = writeln!(
                    out,
                    "  policy {} at {} by {}: {:?}",
                    r.number,
                    r.at,
                    r.actor.get(),
                    r.change
                );
            }
        }
        for (id, a) in &state.auctions {
            let _ = writeln!(out, "auction {id}: leader {:?}", a.leader());
        }
        Ok(out)
    }
    .await;
    let _ = std::fs::remove_dir_all(dir);
    result
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use comfort::prelude::{ComfortConfig, ComfortEngine, StorageActor, TileFlags, VersionToken};
    use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

    type Reply<'a, T> =
        std::pin::Pin<Box<dyn std::future::Future<Output = ComfortResult<T>> + Send + 'a>>;

    /// Store whose journal writes fail before (1) or after (2) taking effect, or
    /// that stops answering afterwards (3). Add 10 for each write that still
    /// succeeds first, and 100 to fail documents such as auctions instead. With 5
    /// they hang until that is changed.
    pub(super) struct Faulty(pub WalStorage, pub AtomicU8);
    impl Faulty {
        fn down(&self) -> ComfortResult<()> {
            match self.1.load(Relaxed) {
                4 => Err(ComfortError::storage("unreachable")),
                _ => Ok(()),
            }
        }
    }
    impl KeyValueStore for Faulty {
        fn get<'a>(
            &'a self,
            ns: &'a str,
            key: &'a str,
        ) -> Reply<'a, Option<(bytes::Bytes, VersionToken)>> {
            Box::pin(async move {
                self.down()?;
                self.0.get(ns, key).await
            })
        }
        fn put_cas<'a>(
            &'a self,
            actor: StorageActor,
            ns: &'a str,
            key: &'a str,
            value: bytes::Bytes,
            expected: Option<VersionToken>,
        ) -> Reply<'a, VersionToken> {
            Box::pin(async move {
                self.down()?;
                let lost = || Err(ComfortError::storage("reply lost"));
                let fault = self.1.load(Relaxed);
                // The hundreds select what fails: the journal or documents.
                let hit = match fault / 100 {
                    0 => ns == "journal",
                    _ => ns.starts_with("kelp-"),
                };
                if fault == 0 || !hit {
                    return self.0.put_cas(actor, ns, key, value, expected).await;
                }
                if fault % 100 >= 10 {
                    self.1.store(fault - 10, Relaxed);
                    return self.0.put_cas(actor, ns, key, value, expected).await;
                }
                let kind = fault % 10;
                if kind == 5 {
                    while self.1.load(Relaxed) == fault {
                        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                    }
                    return self.0.put_cas(actor, ns, key, value, expected).await;
                }
                self.1.store(if kind == 3 { 4 } else { 0 }, Relaxed);
                if kind > 1 {
                    self.0.put_cas(actor, ns, key, value, expected).await?;
                }
                lost()
            })
        }
        fn delete<'a>(&'a self, actor: StorageActor, ns: &'a str, key: &'a str) -> Reply<'a, bool> {
            self.0.delete(actor, ns, key)
        }
        fn list_keys<'a>(
            &'a self,
            ns: &'a str,
            prefix: &'a str,
            limit: usize,
        ) -> Reply<'a, Vec<String>> {
            self.0.list_keys(ns, prefix, limit)
        }
    }

    #[tokio::test]
    async fn a_lost_reply_neither_repeats_nor_forgets_a_purchase() {
        let store = Faulty(WalStorage::in_memory(), AtomicU8::new(0));
        let ledger = Ledger::start(Backend::Faulty(Box::new(store)), Options::default())
            .await
            .unwrap();
        let fault = |n| match &*ledger.backend {
            Backend::Faulty(f) => f.1.store(n, Relaxed),
            _ => unreachable!(),
        };
        let a = who(1);
        ledger.bag(a).await.unwrap();
        fault(1);
        assert!(ledger.purchase(a, order(1, 5, 0, 10)).await.is_err());
        assert_eq!(ledger.bag(a).await.unwrap().1, 100, "nothing was stored");
        fault(2);
        let done = ledger.purchase(a, order(2, 5, 0, 10)).await.unwrap();
        assert!(matches!(done, Purchase::Done { credits: 90, .. }));
        assert_eq!(ledger.purchase(a, order(2, 5, 0, 10)).await.unwrap(), done);
        // The outcome cannot be determined, so nothing further is accepted.
        fault(3);
        assert!(ledger.purchase(a, order(3, 5, 0, 10)).await.is_err());
        fault(0);
        assert!(ledger.purchase(a, order(4, 5, 0, 10)).await.is_err());
        assert!(ledger.close().await.is_err());
    }

    pub(in crate::listener) struct Dir(pub std::path::PathBuf);
    impl Dir {
        pub fn new() -> Self {
            let n = crate::accounts::random_id().unwrap().get();
            let dir = std::env::temp_dir().join(format!("kelp-live-ledger-{n}"));
            std::fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        async fn open(&self) -> Ledger {
            self.open_with(Options::default()).await
        }
        pub async fn open_with(&self, options: Options) -> Ledger {
            let wal = WalStorage::open_wal(self.0.join("ledger.wal")).unwrap();
            Ledger::start(Backend::Wal(Box::new(wal)), options)
                .await
                .unwrap()
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    pub(in crate::listener) fn who(n: u64) -> AccountId {
        AccountId::new(n).unwrap()
    }
    pub(super) fn order(page: u64, dirt: u32, rock: u32, cost: u64) -> Order<'static> {
        Order {
            key: "pack",
            page,
            dirt,
            rock,
            cost,
            day: None,
        }
    }

    #[tokio::test]
    async fn purchases_happen_once_and_survive_a_crash() {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let a = who(1);
        let start = vec![(18, 1), (32, 1)];
        assert_eq!(
            ledger.bag(a).await.unwrap(),
            (start, ALLOWANCE as i32, History::default())
        );
        let first = ledger.purchase(a, order(1, 0, 5, 15)).await.unwrap();
        let Purchase::Done {
            credits,
            history,
            bag,
        } = &first
        else {
            panic!("{first:?}")
        };
        assert_eq!((*credits, history.rows[0]), (85, [0, 5, 15, 85]));
        assert_eq!(*bag, [(10, 5), (18, 1), (32, 1)]);
        // The same page again, as after a lost reply.
        assert_eq!(ledger.purchase(a, order(1, 0, 5, 15)).await.unwrap(), first);
        // A crash: nothing is folded or closed.
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!(ledger.purchase(a, order(1, 0, 5, 15)).await.unwrap(), first);
        assert_eq!(ledger.bag(a).await.unwrap().1, 85);
        assert_eq!(ledger.bag(who(2)).await.unwrap().1, 100);
    }

    #[tokio::test]
    async fn refused_purchases_change_nothing() {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let a = who(1);
        ledger.purchase(a, order(1, 190, 0, 90)).await.unwrap();
        let before = ledger.bag(a).await.unwrap();
        let try_order = |o| ledger.purchase(a, o);
        assert_eq!(try_order(order(2, 1, 0, 11)).await.unwrap(), Purchase::Poor);
        // Rock would fit, dirt does not: neither is granted.
        assert_eq!(try_order(order(3, 11, 1, 5)).await.unwrap(), Purchase::Full);
        assert_eq!(ledger.bag(a).await.unwrap(), before);
        let daily = |page, day| Order {
            day: Some(day),
            ..order(page, 1, 0, 1)
        };
        assert!(matches!(
            try_order(daily(4, 9)).await.unwrap(),
            Purchase::Done { .. }
        ));
        assert_eq!(try_order(daily(5, 9)).await.unwrap(), Purchase::Claimed);
        assert!(matches!(
            try_order(daily(6, 10)).await.unwrap(),
            Purchase::Done { .. }
        ));
        assert_eq!(ledger.bag(a).await.unwrap().2.last_daily, 10);
    }

    #[tokio::test]
    async fn worlds_owners_and_edits_survive_crash_autosave_and_shutdown() -> ComfortResult<()> {
        let dir = Dir::new();
        let id = WorldId::parse("COVE42")?;
        let a = who(1);
        let start = vec![(18, 1), (32, 1)];
        let dirt = TileCell::solid(item(2));
        let mut spot = None;
        for round in 0..3u32 {
            let ledger = dir.open().await;
            let mut engine = ComfortEngine::new(ComfortConfig::default())?;
            let state = engine.state_mut();
            // Another first visitor after the restart does not take ownership.
            ledger
                .enter(state, &id, Some(if round == 0 { a } else { who(2) }))
                .await?;
            assert_eq!(ledger.owners().await, [(id.clone(), a)]);
            let w = &state.worlds[&id];
            let x = w.width_tiles() / 2 + 2;
            let y = *spot.get_or_insert_with(|| {
                (0..w.height_tiles())
                    .find(|y| w.get_tile(x, *y).unwrap().is_solid())
                    .unwrap()
            });
            for n in 0..round {
                assert_eq!(w.get_tile(x + n, y).unwrap().fg_raw, 0, "round {round}");
            }
            assert!(w
                .get_tile(w.width_tiles() / 2, y)
                .unwrap()
                .flags
                .contains(TileFlags::PROTECTED));
            ledger.bag(a).await?;
            // Dig, put it back, then dig again.
            let mut air = TileCell::AIR;
            air.bg_raw = w.get_tile(x + round, y).unwrap().bg_raw;
            let place = (x + round, y);
            let bag = |n: u16| match n {
                0 => start.clone(),
                n => [vec![(2, n)], start.clone()].concat(),
            };
            let held = round as u16;
            // A stale view of the bag is refused.
            assert!(ledger.edit(a, &id, place, air, &bag(held)).await.is_err());
            ledger.edit(a, &id, place, air, &bag(held + 1)).await?;
            let mut back = dirt;
            back.bg_raw = air.bg_raw;
            ledger.edit(a, &id, place, back, &bag(held)).await?;
            ledger.edit(a, &id, place, air, &bag(held + 1)).await?;
            match round {
                0 => {} // Crash with everything still in the journal.
                1 => ledger.maintain(0).await?,
                _ => ledger.close().await?,
            }
        }
        let report = inspect(&dir.0.join("ledger.wal")).await?;
        assert!(
            report.contains("reconciled") && report.contains("COVE42: revision 11"),
            "{report}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn many_edits_keep_the_journal_short() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let id = WorldId::parse("LONG")?;
        ledger.enter(engine.state_mut(), &id, None).await?;
        let a = who(1);
        ledger.purchase(a, order(1, 1, 0, 1)).await?;
        let (full, empty) = (vec![(2, 1), (18, 1), (32, 1)], vec![(18, 1), (32, 1)]);
        for n in 0..100u64 {
            ledger
                .edit(a, &id, (0, 0), TileCell::solid(item(2)), &empty)
                .await?;
            ledger.edit(a, &id, (0, 0), TileCell::AIR, &full).await?;
            for step in 0..20 {
                ledger.maintain(n * SAVE_INTERVAL_MS + step).await?;
            }
        }
        let left = ledger.kv().list_keys("journal", "", 1000).await?.len();
        assert!(left <= 2 * SNAPSHOT_EVERY as usize, "{left}");
        ledger.close().await?;
        assert!(ledger.kv().list_keys("journal", "", 1000).await?.is_empty());
        Ok(())
    }

    /// Two players change one world within one step.
    async fn batch(ledger: &Ledger, id: &WorldId) -> [ComfortResult<u64>; 3] {
        let bag = |n: u16| match n {
            0 => vec![(18, 1), (32, 1)],
            n => vec![(2, n), (18, 1), (32, 1)],
        };
        let (dirt, air) = (TileCell::solid(item(2)), TileCell::AIR);
        [
            ledger.edit_later(who(1), id, (0, 0), dirt, &bag(4)).await,
            ledger.edit_later(who(2), id, (1, 0), dirt, &bag(4)).await,
            ledger.edit_later(who(1), id, (0, 0), air, &bag(5)).await,
        ]
    }
    async fn two_players(ledger: &Ledger) -> ComfortResult<WorldId> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let id = WorldId::parse("SHARED")?;
        ledger.enter(engine.state_mut(), &id, None).await?;
        for n in 1..=2 {
            ledger.purchase(who(n), order(n, 5, 0, 1)).await?;
        }
        Ok(id)
    }
    async fn dirt(ledger: &Ledger, n: u64) -> u16 {
        let bag = ledger.bag(who(n)).await.unwrap().0;
        bag.iter().find(|(i, _)| *i == 2).map_or(0, |(_, n)| *n)
    }

    #[tokio::test]
    async fn edits_of_one_step_are_one_write_and_survive_a_crash() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let id = two_players(&ledger).await?;
        let entries = || async { ledger.kv().list_keys("journal", "", 1000).await };
        let before = entries().await?.len();
        for r in batch(&ledger, &id).await {
            r?;
        }
        assert_eq!(entries().await?.len(), before, "nothing is stored yet");
        assert!(ledger.store_edits().await.is_empty());
        assert_eq!(entries().await?.len(), before + 1);
        // Stored together with the purchase that needs it.
        ledger
            .edit_later(
                who(1),
                &id,
                (5, 0),
                TileCell::solid(item(2)),
                &vec![(2, 4), (18, 1), (32, 1)],
            )
            .await?;
        ledger.purchase(who(2), order(9, 1, 0, 1)).await?;
        // These are not stored and nobody was told, so they may disappear.
        let bag = vec![(2, 3), (18, 1), (32, 1)];
        let dirt_block = TileCell::solid(item(2));
        ledger
            .edit_later(who(1), &id, (6, 0), dirt_block, &bag)
            .await?;
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!((dirt(&ledger, 1).await, dirt(&ledger, 2).await), (4, 5));
        for (x, fg) in [(0, 0), (1, 2), (5, 2), (6, 0)] {
            assert_eq!(ledger.tile(&id, (x, 0)).await.unwrap().fg_raw, fg, "{x}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn a_failed_batch_is_taken_back_completely() -> ComfortResult<()> {
        // Refused, stored without an answer, and an unknown result.
        for (kind, kept, usable) in [(1, false, true), (2, true, true), (3, false, false)] {
            let store = Faulty(WalStorage::in_memory(), AtomicU8::new(0));
            let backend = Backend::Faulty(Box::new(store));
            let ledger = Ledger::start(backend, Options::default()).await?;
            let fault = |n| match &*ledger.backend {
                Backend::Faulty(f) => f.1.store(n, Relaxed),
                _ => unreachable!(),
            };
            let id = two_players(&ledger).await?;
            let tickets = batch(&ledger, &id).await.map(|r| r.unwrap());
            assert!(tickets.iter().all(|t| *t == tickets[0]));
            fault(kind);
            let lost = ledger.store_edits().await;
            fault(0);
            assert_eq!(lost.contains(&tickets[0]), !kept, "{kind}");
            if !usable {
                assert!(batch(&ledger, &id).await.iter().all(Result::is_err));
                assert!(ledger.close().await.is_err());
                continue;
            }
            let left = if kept { 4 } else { 5 };
            assert_eq!((dirt(&ledger, 1).await, dirt(&ledger, 2).await), (5, left));
            let there = ledger.tile(&id, (1, 0)).await.unwrap().fg_raw;
            assert_eq!(there, if kept { 2 } else { 0 });
            // Another commit stores the batch first and does not hide its loss.
            let more = vec![(2, 4), (18, 1), (32, 1)];
            let dirt_block = TileCell::solid(item(2));
            let next = ledger
                .edit_later(who(1), &id, (3, 0), dirt_block, &more)
                .await?;
            assert_ne!(next, tickets[0]);
            fault(1);
            {
                let mut state = ledger.settled().await;
                let (_, prepared) = state.economy.prepare_container(|id| {
                    Ok(Container::new(id, ContainerKind::Backpack, 4)?.owned_by(who(9)))
                })?;
                ledger.commit(&mut state, prepared).await?;
            }
            assert_eq!(ledger.store_edits().await, [next]);
            assert_eq!(dirt(&ledger, 1).await, 5);
            // A purchase shares the fate of its batch, and can be repeated.
            ledger
                .edit_later(who(1), &id, (3, 0), dirt_block, &more)
                .await?;
            fault(1);
            assert!(ledger.purchase(who(1), order(7, 1, 0, 1)).await.is_err());
            assert_eq!(dirt(&ledger, 1).await, 5);
            ledger.purchase(who(1), order(7, 1, 0, 1)).await?;
            assert_eq!(dirt(&ledger, 1).await, 6);
            ledger.close().await?;
        }
        Ok(())
    }

    #[tokio::test]
    async fn edits_on_top_of_a_failed_batch_go_with_it() -> ComfortResult<()> {
        // Refused, stored without an answer, and an unknown result.
        for (kind, kept, usable) in [(1, false, true), (2, true, true), (3, false, false)] {
            let store = Faulty(WalStorage::in_memory(), AtomicU8::new(0));
            let backend = Backend::Faulty(Box::new(store));
            let ledger = Ledger::start(backend, Options::default()).await?;
            let fault = |n| match &*ledger.backend {
                Backend::Faulty(f) => f.1.store(n, Relaxed),
                _ => unreachable!(),
            };
            let id = two_players(&ledger).await?;
            // From here on the world is due to be saved.
            ledger.maintain(0).await?;
            let first = batch(&ledger, &id).await.map(|r| r.unwrap())[0];
            assert_eq!(ledger.progress().await, (first, vec![]), "not begun");
            fault(kind);
            // Writes the batch, and a copy of the world that needs it.
            ledger.state.lock().await.round = Some(Round {
                from: 0,
                worlds: vec![id.clone()],
            });
            ledger.work(1).await?;
            assert!(ledger.state.lock().await.chore.is_some());
            let bag = vec![(2, 4), (18, 1), (32, 1)];
            let cell = TileCell::solid(item(2));
            let second = ledger.edit_later(who(1), &id, (3, 0), cell, &bag).await?;
            assert_eq!(second, first + 1);
            let mut lost = Vec::new();
            loop {
                let (decided, more) = ledger.progress().await;
                lost.extend(more);
                if decided > first {
                    break;
                }
                tokio::task::yield_now().await;
            }
            fault(0);
            if kept {
                assert!(lost.is_empty());
                assert!(ledger.store_edits().await.is_empty());
            } else {
                assert_eq!(lost, [first, second]);
            }
            if !usable {
                assert!(ledger.close().await.is_err());
            }
            // Only what is stored counts, so a copy saved too early would show.
            drop(ledger.settled().await);
            let backend = Arc::try_unwrap(ledger.backend).ok().unwrap();
            let ledger = Ledger::start(backend, Options::default()).await?;
            let there = ledger.tile(&id, (1, 0)).await.unwrap().fg_raw;
            let bags = (dirt(&ledger, 1).await, dirt(&ledger, 2).await);
            match (kept, usable) {
                (true, _) => assert_eq!((there, bags), (2, (4, 4))),
                (false, true) => assert_eq!((there, bags), (0, (5, 5))),
                // The write had arrived, but nobody could be told.
                _ => assert_eq!((there, bags), (2, (5, 4))),
            }
        }
        Ok(())
    }

    impl Ledger {
        /// A ledger in memory whose store fails on request, see [`Faulty`].
        pub(in crate::listener) async fn unreliable(options: Options) -> ComfortResult<Self> {
            let store = Faulty(WalStorage::in_memory(), AtomicU8::new(0));
            Self::start(Backend::Faulty(Box::new(store)), options).await
        }
        pub(in crate::listener) fn fault(&self, n: u8) {
            if let Backend::Faulty(f) = &*self.backend {
                f.1.store(n, Relaxed);
            }
        }
    }

    /// First visit, purchase, rights and a block, each before the last is stored.
    async fn mixed(ledger: &Ledger, id: &WorldId) -> ComfortResult<Vec<u64>> {
        let (owner, guest) = (who(1), who(3));
        assert_eq!(ledger.bag(guest).await?.1, 100);
        let (done, bought) = ledger.purchase_later(guest, order(1, 5, 0, 10)).await?;
        assert!(matches!(done, Purchase::Done { credits: 90, .. }));
        let (_, more) = ledger.purchase_later(guest, order(2, 5, 0, 10)).await?;
        let cell = TileCell::solid(item(2));
        let bag = vec![(2, 9), (18, 1), (32, 1)];
        let place = |x| ledger.edit_later(guest, id, (x, 0), cell, &bag);
        assert!(place(5).await.is_err(), "not on the list yet");
        let build = crate::worlds::Policy::Access(crate::permissions::AccessChange::SetLevel {
            target: guest,
            level: crate::permissions::Access::Build,
        });
        let (_, listed) = ledger.manage_later(owner, id, build).await?;
        let placed = place(5).await?;
        let rect = crate::base::TileRect::new(TilePos::new(6, 0), 2, 1);
        let (tiles, filled) = ledger
            .fill_later(guest, id, rect, Some(2), |_, _| false)
            .await?;
        assert_eq!(tiles.len(), 2);
        // Entering again needs nothing from the disk either.
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        ledger.enter(engine.state_mut(), id, None).await?;
        let more = more.expect("new");
        Ok(vec![bought.expect("new"), more, listed, placed, filled])
    }

    #[tokio::test]
    async fn nothing_waits_for_a_stuck_disk_and_all_of_it_counts_or_none() -> ComfortResult<()> {
        let options = Options {
            enforce: true,
            ..Options::default()
        };
        // Stored at last, refused, and stored without an answer.
        for (kind, kept) in [(0, true), (1, false), (2, true)] {
            let ledger = Ledger::unreliable(options).await?;
            let fault = |n| ledger.fault(n);
            let mut engine = ComfortEngine::new(ComfortConfig::default())?;
            let id = WorldId::parse("MINE")?;
            ledger.enter(engine.state_mut(), &id, Some(who(1))).await?;
            ledger.purchase(who(2), order(1, 5, 0, 1)).await?;
            let before = ledger.state.lock().await.economy.revision();
            // One batch hangs, and everything else happens on top of it.
            fault(5);
            let (_, first) = ledger.purchase_later(who(2), order(2, 5, 0, 1)).await?;
            ledger.work(0).await?;
            let limit = std::time::Duration::from_secs(5);
            let quick = tokio::time::timeout(limit, mixed(&ledger, &id)).await;
            let tickets = quick.expect("waited for the disk")?;
            assert_eq!(ledger.progress().await, (first.unwrap(), vec![]));
            assert!(tickets.iter().all(|t| *t == first.unwrap() + 1));
            fault(0);
            {
                let mut state = ledger.state.lock().await;
                ledger.finish_flight(&mut state).await?;
                // Purchases, bag, rights and tiles are a single entry.
                assert_eq!(state.economy.revision(), before + 2);
            }
            fault(kind);
            let lost = ledger.store_edits().await;
            fault(0);
            assert_eq!(lost.contains(&tickets[0]), !kept);
            let live = ledger.state.lock().await.economy.clone();
            let backend = Arc::try_unwrap(ledger.backend).ok().unwrap();
            let ledger = Ledger::start(backend, options).await?;
            assert_eq!(ledger.state.lock().await.economy, live, "as after a crash");
            let land = ledger.land(&id).await.unwrap();
            let there = ledger.tile(&id, (6, 0)).await.unwrap().fg_raw;
            let (bag, credits, history) = ledger.bag(who(3)).await?;
            let bought = history.rows.iter().filter(|r| r[2] > 0).count();
            match kept {
                true => {
                    assert_eq!((credits, bought, there, land.audit.len()), (80, 2, 2, 1));
                    assert_eq!(bag, [(2, 7), (18, 1), (32, 1)]);
                }
                false => {
                    assert_eq!((credits, bought, there, land.audit.len()), (100, 0, 0, 0));
                    assert_eq!(bag, [(18, 1), (32, 1)]);
                }
            }
            assert_eq!(ledger.bag(who(2)).await?.1, 98);
            // The economy is still consistent and accepts the same order again.
            let again = ledger.purchase(who(3), order(1, 5, 0, 10)).await?;
            let credits_left = if kept { 80 } else { 90 };
            assert!(matches!(again, Purchase::Done { credits, .. } if credits == credits_left));
        }
        Ok(())
    }

    #[tokio::test]
    async fn the_log_shrinks_while_running_and_loses_nothing() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let id = two_players(&ledger).await?;
        for r in batch(&ledger, &id).await {
            r?;
        }
        let size = || std::fs::metadata(dir.0.join("ledger.wal")).unwrap().len();
        let mut state = ledger.settled().await;
        // Entries that are in a snapshot are outdated, but still in the log.
        ledger.fold(&mut state).await?;
        let before = size();
        assert_eq!(shrink(&ledger.backend, state.compacted, before)?, None);
        assert_eq!(size(), before, "not larger than the limit");
        state.compacted = shrink(&ledger.backend, state.compacted, 1)?.unwrap();
        assert!(size() < before && state.compacted == size());
        let after = size();
        assert_eq!(shrink(&ledger.backend, state.compacted, 1)?, None);
        assert_eq!(size(), after, "nothing to gain yet");
        drop(state);
        // Writing goes on in the new file and a crash finds everything.
        ledger.purchase(who(1), order(9, 1, 0, 1)).await?;
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!((dirt(&ledger, 1).await, dirt(&ledger, 2).await), (6, 4));
        assert_eq!(ledger.tile(&id, (1, 0)).await.unwrap().fg_raw, 2);
        Ok(())
    }
}
