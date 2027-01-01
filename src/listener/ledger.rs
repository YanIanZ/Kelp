//! Durable wallets, bags and worlds. Everything of value is stored here and nowhere
//! else. Bags in the account directory and `kelp.inventory` are from before and are
//! neither read nor changed.
//!
//! Every change is one journal entry, so a purchase or a dug block is either
//! complete or did not happen. Worlds and the economy are folded into snapshots
//! by [`Ledger::maintain`] and [`Ledger::close`].
pub(super) mod announcements;
pub(super) mod backups;
mod cases;
mod chemistry;
mod database;
mod forging;
mod ground;
mod kitchen;
mod land;
pub(super) mod league;
#[cfg(test)]
mod load;
mod lockers;
pub(super) mod locks;
pub(super) mod market;
pub(super) mod parcels;
pub(super) mod pets;
pub(super) mod rewards;
mod sewing;
pub(super) mod steam;
pub(super) mod vault;
pub(super) mod vending;
mod wealth;
mod worms;
pub(crate) use backups::{backup, restore};
pub(crate) use database::{export, import, inspect, migrate};
use ground::Moved;
pub(super) use land::Land;

use super::boards::{Act, Board};
use super::dice::{self, Dice};
use super::signs::Words;
use super::{gauge, generated, records, shop::History, store::Bag};
use crate::base::{ComfortError, ComfortResult, CurrencyId, TilePos};
use crate::economy::{
    Bundle, Currency, CurrencyRegistry, Economy, Entry, Holder, JournalEntry, Prepared,
    TransactionBuilder,
};
use crate::gameplay::Offer;
use crate::integrations::comfort_world;
use crate::inventory::{Container, ContainerKind, ItemStack};
use crate::items::{ItemBuilder, ItemCatalog, ItemDefinition};
use crate::permissions::{Access, WorldAction};
use crate::social::{Groups, GuildLeague, Moderation, Relations};
use crate::storage::{Recovered, Repository, StoredAuction, Version};
use crate::worlds::{Authority, Tile, TileDetail, World};
use comfort::prelude::{
    AccountId, EngineState, IdempotencyKey, ItemId, KeyValueStore, RedbStorage, TileCell,
    WalStorage, WorldId,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::{oneshot, Mutex, MutexGuard};
use tokio::task::JoinHandle;

pub(super) const CAPACITY: u32 = 200;
/// Kinds a bag can hold, as many as Comfort gives a player.
pub(super) const SLOTS: usize = 36;
const ALLOWANCE: u64 = 100;
const SAVE_INTERVAL_MS: u64 = 5_000;
/// Commits between snapshots of the economy.
const SNAPSHOT_EVERY: u64 = 64;
/// Most entries deleted per step, because each deletion is synced to disk.
const TRIM: u64 = 8;
/// Edits in one journal entry. A step rarely has more than one per player.
const MAX_BATCH: usize = 256;
/// How long changes are collected before they are written, unless a step comes first.
const COLLECT: Duration = Duration::from_millis(10);
const MAX_WORLDS: usize = 256;
/// Worlds being generated and stored at the same time.
const MAX_BIRTHS: usize = 4;
const DAILY: &str = "daily deal ";

enum Backend {
    Redb(RedbStorage),
    /// The file of earlier builds, only for copies that are inspected or moved.
    Log(Box<WalStorage>),
    #[cfg(test)]
    Faulty(Box<tests::Faulty>),
}

impl Backend {
    fn kv(&self) -> &dyn KeyValueStore {
        match self {
            Self::Redb(store) => store,
            Self::Log(store) => store.as_ref(),
            #[cfg(test)]
            Self::Faulty(store) => store.as_ref(),
        }
    }
}

/// Access to the small records of accounts. It does not keep the database open, so that
/// [`Ledger::shut`] can close it while others still hold one of these.
#[derive(Clone)]
pub(super) struct Records(Weak<Backend>);
/// Keeps the database open. Hold it only for one piece of work.
pub(super) struct Held(Arc<Backend>);
impl Records {
    pub fn hold(&self) -> ComfortResult<Held> {
        let open = self.0.upgrade().map(Held);
        open.ok_or_else(|| ComfortError::storage("database is closed"))
    }
}
impl Held {
    pub fn repo(&self) -> Repository<'_> {
        Repository::new(self.0.kv())
    }
}

/// Optional behavior. Everything off is what earlier builds did.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Options {
    /// Auctions, offers and trades.
    pub market: bool,
    /// Additional terrain in worlds generated from now on.
    pub features: bool,
    /// Sells and edits [`super::blocks`]. What players have is kept without it.
    pub blocks: bool,
    /// Sells them as the original game does, see [`super::wares`].
    pub original: bool,
}

struct Live {
    world: World,
    version: Version,
    saved: u64,
}

pub(super) type Task<T> = JoinHandle<ComfortResult<T>>;

/// A batch that is being written while the simulation goes on.
struct Flight {
    ticket: u64,
    entry: JournalEntry,
    phase: Phase,
}
enum Phase {
    /// Ends with what is stored if the batch is not and never will be.
    Writing(Task<Option<(Box<Recovered>, ComfortError)>>),
    /// Reads worlds again after a failure.
    Restoring {
        task: Task<(Economy, BTreeMap<WorldId, Live>)>,
        lost: Vec<u64>,
    },
}
impl Flight {
    fn is_finished(&self) -> bool {
        match &self.phase {
            Phase::Writing(task) => task.is_finished(),
            Phase::Restoring { task, .. } => task.is_finished(),
        }
    }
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
}
impl Chore {
    fn is_finished(&self) -> bool {
        match self {
            Self::World { task, .. } => task.is_finished(),
            Self::Economy { task, .. } => task.is_finished(),
            Self::Trim(task) => task.is_finished(),
        }
    }
}

fn busy() -> ComfortError {
    ComfortError::rate_limited("Storage is busy. Try again.")
}

/// Waits for a task. It stays in place if the caller is cancelled.
pub(super) async fn outcome<T>(task: &mut Task<T>) -> ComfortResult<T> {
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
    /// When the first of them was made.
    since: Instant,
    /// Number of the current batch.
    ticket: u64,
    /// Batches that were taken back since the last [`Ledger::progress`].
    lost: Vec<u64>,
    round: Option<Round>,
    trim_to: u64,
    trimmed: u64,
    worlds: BTreeMap<WorldId, Live>,
    births: BTreeMap<WorldId, Task<(World, Version)>>,
    auctions: BTreeMap<String, StoredAuction>,
    offers: BTreeMap<String, Offer>,
    offers_version: Version,
    /// DigiVends by world, as of a revision of it. Only [`Ledger::machines`] uses it.
    machines: BTreeMap<WorldId, (Option<u64>, Vec<TilePos>)>,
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
    /// See [`COLLECT`].
    collect: Duration,
    /// Held while upkeep writes, and while the store is read after an error.
    upkeep: Arc<Mutex<()>>,
    gauges: Arc<std::sync::Mutex<gauge::Storage>>,
    state: Mutex<State>,
}

/// A pack from Kelp Supply at the price that was shown.
pub(super) struct Order<'a> {
    pub key: &'a str,
    /// Identifies the page the offer was on. One page sells one pack.
    pub page: u64,
    /// Items and how many of them. None of an item is allowed.
    pub goods: Vec<(u16, u32)>,
    pub cost: u64,
    /// Day of a daily deal, which each account can claim once.
    pub day: Option<u32>,
}

// Looked at once and gone.
#[allow(clippy::large_enum_variant)]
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
/// Most gems of one player.
const MOST_GEMS: u64 = 1_000_000;
/// Gems. The name is older than they are and stands in every database.
pub(super) fn gem() -> CurrencyId {
    credit()
}
fn credit() -> CurrencyId {
    CurrencyId::parse("credit").expect("valid slug")
}
/// Gems of a new account, if a test needs more.
static GIVEN: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
pub(super) fn set_allowance(gems: &str) -> ComfortResult<()> {
    let gems = gems.parse::<u64>().ok();
    let gems = gems.filter(|n| (ALLOWANCE..=10_000).contains(n));
    let gems =
        gems.ok_or_else(|| ComfortError::config("KELP_QA_ALLOWANCE has to be 100 to 10000 gems"))?;
    let _ = GIVEN.set(gems);
    Ok(())
}
fn currencies(transferable: bool) -> ComfortResult<CurrencyRegistry> {
    let mut all = CurrencyRegistry::default();
    all.register(Currency {
        id: credit(),
        name: "Gems".into(),
        symbol: "G".into(),
        decimals: 0,
        max_balance: MOST_GEMS,
        transferable,
    })?;
    Ok(all)
}
/// A tree in a world, or a provider since its last harvest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Plant {
    /// Milliseconds of the clock.
    pub at: u64,
    pub fruit: u8,
    pub spliced: bool,
    pub splice: Option<(u32, u32, AccountId)>,
}
impl Plant {
    fn detail(self, seed: u32) -> TileDetail {
        let mut data = BTreeMap::from([("fruit".into(), self.fruit.to_string())]);
        if self.spliced {
            data.insert("spliced".into(), "1".into());
        }
        if let Some((a, b, by)) = self.splice {
            data.insert("splice".into(), format!("{a},{b},{}", by.get()));
        }
        TileDetail {
            planted: Some((item(seed.into()), self.at)),
            data,
            ..TileDetail::default()
        }
    }
    fn read(detail: &TileDetail) -> Option<Self> {
        let splice = detail.data.get("splice").and_then(|s| {
            let mut parts = s.split(',');
            let a = parts.next()?.parse().ok()?;
            let b = parts.next()?.parse().ok()?;
            let by = AccountId::new(parts.next()?.parse().ok()?)?;
            parts.next().is_none().then_some((a, b, by))
        });
        Some(Self {
            at: detail.planted?.1,
            fruit: detail
                .data
                .get("fruit")
                .map_or(1, |n| n.parse().unwrap_or(1)),
            spliced: detail.data.contains_key("spliced"),
            splice,
        })
    }
}

/// Something that a broken block or a tree leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Left {
    pub raw: u32,
    pub count: u32,
    /// Place in pixels.
    pub at: (u32, u32),
}

/// How an edit differs from exchanging blocks one for one.
#[derive(Clone, Debug, Default)]
pub(super) struct Extra {
    /// Lies on the ground, instead of what was taken away going into the bag.
    pub leaves: Option<Vec<Left>>,
    /// Leaves the bag instead of the blocks that were placed.
    pub spends: Option<u32>,
    pub plant: Option<Plant>,
    /// What a new sign or door knows.
    pub words: Option<Words>,
}

/// What a tool changes about a tile without replacing it.
#[derive(Clone, Copy, Debug)]
pub(super) enum Touch {
    Looks(crate::worlds::TileFlags),
    /// A tree of this seed gets older.
    Grows(u32, Plant),
}

/// Everything the live listener knows.
pub(crate) fn catalog() -> ComfortResult<ItemCatalog> {
    let more = super::blocks::all().iter().map(|b| b.definition());
    let clothes = super::blocks::clothes().iter().map(|c| c.definition());
    let goods = super::blocks::goods().iter().map(|g| g.definition());
    let more = more.chain(clothes).chain(goods);
    // Without an item file there is nothing that makes a pet.
    #[cfg(test)]
    let more = more
        .chain(pets::tests::toys())
        .chain(wealth::tests::locks());
    collect(
        basics()?
            .into_iter()
            .chain(more.collect::<ComfortResult<Vec<_>>>()?)
            .chain([gems()?])
            .chain(super::blocks::seeds().collect::<ComfortResult<Vec<_>>>()?),
    )
}
fn collect(items: impl IntoIterator<Item = ItemDefinition>) -> ComfortResult<ItemCatalog> {
    ItemCatalog::new(items)
        .map_err(|issues| ComfortError::internal(format!("live catalog: {issues:?}")))
}
/// Gems on the ground. Nobody has them in a bag.
fn gems() -> ComfortResult<ItemDefinition> {
    ItemBuilder::new(crate::entities::GEMS.get(), "gems", "Gems")
        .stack(CAPACITY as u16)
        .untradable()
        .build()
}
/// The four items every server has.
pub(crate) fn basic_catalog() -> ComfortResult<ItemCatalog> {
    collect(basics()?)
}
fn basics() -> ComfortResult<[ItemDefinition; 4]> {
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
    Ok([
        block(2, "dirt", "Dirt")?,
        block(10, "rock", "Rock")?,
        tool(18, "fist", "Fist")?,
        tool(32, "wrench", "Wrench")?,
    ])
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
    let mut out = History::default();
    let mut rows = Vec::new();
    for receipt in economy.history(holder) {
        let (mut cost, mut goods) = (0, Vec::new());
        for entry in &receipt.entries {
            match entry {
                Entry::Money {
                    from: Some(h),
                    amount,
                    ..
                } if *h == holder => cost += amount,
                Entry::Items {
                    to: Some(_),
                    item,
                    count,
                    ..
                } => goods.push((item.get(), *count)),
                _ => {}
            }
        }
        if let Some(day) = receipt.reason.strip_prefix(DAILY) {
            out.last_daily = out.last_daily.max(day.parse().unwrap_or(0));
        }
        let bought = receipt.reason.starts_with("supply ") || receipt.reason.starts_with(DAILY);
        if bought && cost > 0 {
            let small = |n: u64| u8::try_from(n).unwrap_or(u8::MAX);
            let mut row = super::shop::Row {
                cost: u32::try_from(cost).unwrap_or(u32::MAX),
                ..Default::default()
            };
            for (place, (item, n)) in row.goods.iter_mut().zip(goods) {
                *place = (u16::try_from(item).unwrap_or(0), small(n.into()));
            }
            rows.push(row);
        }
    }
    for (row, value) in out.rows.iter_mut().zip(rows) {
        *row = value;
    }
    out
}

impl Ledger {
    /// Opens the database beside the accounts.
    pub async fn open(root: &Path, options: Options) -> super::Result<Self> {
        Ok(Self::start(database::open(root).await?, options).await?)
    }

    async fn start(backend: Backend, options: Options) -> ComfortResult<Self> {
        let ledger = Self {
            backend: Arc::new(backend),
            catalog: catalog()?,
            options,
            collect: COLLECT,
            upkeep: Arc::default(),
            gauges: Arc::default(),
            state: Mutex::new(State {
                economy: Economy::default(),
                batch: None,
                flight: None,
                chore: None,
                batched: 0,
                since: Instant::now(),
                ticket: 0,
                lost: Vec::new(),
                round: None,
                trim_to: 0,
                trimmed: 0,
                worlds: BTreeMap::new(),
                births: BTreeMap::new(),
                auctions: BTreeMap::new(),
                offers: BTreeMap::new(),
                offers_version: Version::NEW,
                machines: BTreeMap::new(),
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
                let live = read(&ledger.backend, &recovered, &id).await?;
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
        Ok(ledger)
    }

    pub fn records(&self) -> Records {
        Records(Arc::downgrade(&self.backend))
    }
    pub fn sells_blocks(&self) -> bool {
        self.options.blocks
    }
    pub fn sells_original(&self) -> bool {
        self.options.blocks && self.options.original
    }
    fn kv(&self) -> &dyn KeyValueStore {
        self.backend.kv()
    }
    fn repo(&self) -> Repository<'_> {
        Repository::new(self.kv())
    }
    async fn recover(&self) -> ComfortResult<Recovered> {
        recover(&self.backend, self.options.market).await
    }
    /// Runs storage work on a thread that may wait for the disk.
    fn background<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Handle, &Backend) -> ComfortResult<T> + Send + 'static,
    ) -> Task<T> {
        let (runtime, backend) = (Handle::current(), self.backend.clone());
        tokio::task::spawn_blocking(move || work(&runtime, &backend))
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
        let (market, upkeep) = (self.options.market, self.upkeep.clone());
        let gauges = self.gauges.clone();
        self.measure(|g| g.waited.note(state.since.elapsed()));
        let task = self.background(move |runtime, backend| {
            runtime.block_on(async {
                let begun = Instant::now();
                let result = Repository::new(backend.kv()).append(&copy).await;
                if let Ok(mut gauges) = gauges.lock() {
                    gauges.commit.note(begun.elapsed());
                }
                let Err(error) = result else {
                    let _ = stored.send(());
                    return Ok(None);
                };
                // Upkeep that needs this batch gives up. Other upkeep must not change
                // the store while it is read.
                drop(stored);
                let _quiet = upkeep.lock().await;
                match resolve(backend, market, &copy).await? {
                    Fate::Stored(_) => Ok(None),
                    Fate::Refused(found) => Ok(Some((found, error))),
                }
            })
        });
        state.flight = Some(Flight {
            ticket,
            entry,
            phase: Phase::Writing(task),
        });
        Some(after)
    }

    /// Waits until the batch that is being written is decided. If it was not stored,
    /// takes it back together with the changes made on top of it.
    async fn finish_flight(&self, state: &mut State) -> ComfortResult<()> {
        let mut result = Ok(());
        while state.flight.is_some() {
            result = self.advance_flight(state).await;
        }
        result
    }

    /// Waits for the current phase. While worlds are read again nothing new is
    /// accepted, because it would be made on top of changes that do not exist.
    async fn advance_flight(&self, state: &mut State) -> ComfortResult<()> {
        let Some(flight) = &mut state.flight else {
            return Ok(());
        };
        let ticket = flight.ticket;
        match &mut flight.phase {
            Phase::Writing(task) => match outcome(task).await {
                Ok(None) => {
                    state.flight = None;
                    Ok(())
                }
                Ok(Some((found, error))) => {
                    let mut lost = vec![ticket];
                    let mut changed: BTreeSet<_> = flight
                        .entry
                        .worlds
                        .iter()
                        .map(|e| e.world.clone())
                        .collect();
                    if let Some(later) = state.batch.take() {
                        changed.extend(later.worlds.into_iter().map(|e| e.world));
                        lost.push(state.ticket);
                        state.ticket += 1;
                        state.batched = 0;
                    }
                    let upkeep = self.upkeep.clone();
                    let task = self.background(move |runtime, backend| {
                        runtime.block_on(async {
                            let _quiet = upkeep.lock().await;
                            let mut worlds = BTreeMap::new();
                            for id in changed {
                                let live = read(backend, &found, &id).await?;
                                worlds.insert(id, live);
                            }
                            Ok((found.economy, worlds))
                        })
                    });
                    flight.phase = Phase::Restoring { task, lost };
                    Err(error)
                }
                Err(error) => {
                    // Nobody knows whether it was stored, so nothing is taken back.
                    state.flight = None;
                    Self::give_up(state, vec![ticket]);
                    Err(error)
                }
            },
            Phase::Restoring { task, lost } => {
                let (result, lost) = (outcome(task).await, std::mem::take(lost));
                state.flight = None;
                // Its bounds may count edits that no longer exist.
                state.round = None;
                match result {
                    Ok((economy, worlds)) => {
                        state.economy = economy;
                        // Revisions that were taken back will be used again.
                        state.machines.retain(|id, _| !worlds.contains_key(id));
                        state.worlds.extend(worlds);
                        state.lost.extend(lost);
                        Err(ComfortError::storage("changes were taken back"))
                    }
                    Err(error) => {
                        Self::give_up(state, lost);
                        Err(error)
                    }
                }
            }
        }
    }
    fn give_up(state: &mut State, lost: Vec<u64>) {
        state.failed = true;
        state.round = None;
        state.lost.extend(lost);
        if state.batch.take().is_some() {
            state.lost.push(state.ticket);
            state.ticket += 1;
            state.batched = 0;
        }
    }
    /// Whether the result of a write could not be found out. Then what is in memory
    /// may be stored or not, and only a restart tells.
    pub async fn is_uncertain(&self) -> bool {
        self.state.lock().await.failed
    }

    /// Which edits are decided by now. Never waits for the disk. All with a number
    /// below the first value are stored, except those of the listed batches.
    pub async fn progress(&self) -> (u64, Vec<u64>) {
        let mut state = self.state.lock().await;
        if state.flight.as_ref().is_some_and(Flight::is_finished) {
            let _ = self.advance_flight(&mut state).await;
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
        match resolve(&self.backend, self.options.market, &attempted).await {
            Ok(Fate::Stored(found)) => {
                state.economy = found.economy;
                Ok(())
            }
            Ok(Fate::Refused(found)) => {
                state.economy = found.economy;
                Err(error)
            }
            Err(_) => {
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
        if matches!(&state.flight, Some(f) if matches!(f.phase, Phase::Restoring { .. })) {
            return Err(busy());
        }
        if state.batch.is_none() {
            state.since = Instant::now();
        }
        state.economy.absorb(&mut state.batch, prepared)?;
        state.batched += 1;
        self.measure(|g| g.deepest = g.deepest.max(state.batched));
        Ok(state.ticket)
    }
    fn measure(&self, note: impl FnOnce(&mut gauge::Storage)) {
        if let Ok(mut gauges) = self.gauges.lock() {
            note(&mut gauges);
        }
    }
    pub fn gauges(&self) -> gauge::Storage {
        self.gauges.lock().map(|g| g.clone()).unwrap_or_default()
    }
    /// Bounds what can pile up while the disk is slow.
    fn room(state: &State) -> ComfortResult<()> {
        match state.batch.is_some() && state.batched >= MAX_BATCH {
            true => Err(busy()),
            false => Ok(()),
        }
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
            Some(bag) => {
                // From a build that knew four items.
                if state.economy.containers().get(bag)?.slots().len() < SLOTS {
                    let mut items = state.economy.containers().begin();
                    items.grow(state.economy.containers(), bag, SLOTS)?;
                    let prepared = state.economy.prepare_items(items)?;
                    self.absorb(state, prepared)?;
                }
                bag
            }
            None => {
                let (bag, prepared) = state.economy.prepare_container(|id| {
                    Ok(Container::new(id, ContainerKind::Backpack, SLOTS)?.owned_by(account))
                })?;
                self.absorb(state, prepared)?;
                bag
            }
        };
        let key = format!("supply:allowance:{}", account.get());
        if !state.economy.is_used(&IdempotencyKey::parse(&key)?) {
            let start = Bundle::default()
                .money(&credit(), *GIVEN.get().unwrap_or(&ALLOWANCE))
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

    /// Bag, credits and purchases, including changes that are not stored yet. Creates
    /// them on first use. Never waits for the disk.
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
        Self::room(&state)?;
        let bag = self.open_bag(&mut state, account)?;
        let ticket;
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
            ticket = match (&state.batch, &state.flight) {
                (Some(_), _) => Some(state.ticket),
                (None, flight) => flight.as_ref().map(|f| f.ticket),
            };
        } else {
            if state.economy.balance(account, &credit()) < order.cost {
                return Ok((Purchase::Poor, None));
            }
            let mut pack = Bundle::default();
            for (block, n) in order.goods {
                if n > 0 {
                    pack = pack.item(item(block.into()), n);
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

    /// Exchanges one block between a bag and a world.
    #[cfg(test)]
    pub async fn edit_later(
        &self,
        account: AccountId,
        id: &WorldId,
        (x, y): (u32, u32),
        replacement: TileCell,
        after: &Bag,
    ) -> ComfortResult<u64> {
        let extra = Extra::default();
        let moved = self.change_later(account, id, (x, y), replacement, after, extra);
        Ok(moved.await?.ticket)
    }

    /// Changes one tile together with a bag, block for block unless `extra` says otherwise.
    /// `after` is the bag the caller expects, so the engine's copy cannot drift from this one.
    ///
    /// Nobody may be told about the edit until [`Self::progress`] says that the batch with
    /// the returned number was stored.
    pub async fn change_later(
        &self,
        account: AccountId,
        id: &WorldId,
        (x, y): (u32, u32),
        replacement: TileCell,
        after: &Bag,
        extra: Extra,
    ) -> ComfortResult<Moved> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let ground = match &extra.leaves {
            Some(leaves) if !leaves.is_empty() => Some((self.ground_of(state, id)?, leaves)),
            _ => None,
        };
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
        let new_raw = replacement.fg_raw;
        // Foreground and background change separately. What stays costs nothing.
        let layers = [(old.fg, new.fg), (old.bg, new.bg)];
        let layers = layers.iter().filter(|(old, new)| old != new);
        let taken: Vec<_> = layers.clone().filter(|l| !l.0.is_air()).collect();
        let placed: Vec<_> = layers.filter(|l| !l.1.is_air()).collect();
        if !taken.is_empty() {
            world.check_action(account, WorldAction::Break, Some(p))?;
        }
        if !placed.is_empty() {
            world.check_action(account, WorldAction::Place, Some(p))?;
        }
        if taken.is_empty() && placed.is_empty() {
            world.check_action(account, WorldAction::ModifyObjects, Some(p))?;
        }
        let containers = state.economy.containers();
        let mut items = containers.begin();
        for layer in taken.iter().filter(|_| extra.leaves.is_none()) {
            let stack = ItemStack::new(item(layer.0 .0.into()), 1);
            items.add(containers, &self.catalog, bag, stack)?;
        }
        let spends = match extra.spends {
            Some(one) => vec![one],
            None => placed.iter().map(|l| l.1 .0.into()).collect(),
        };
        for block in spends {
            items.remove(containers, bag, item(block.into()), 1)?;
        }
        if contents(items.view(containers, bag)?)? != *after {
            return Err(ComfortError::conflict("bag is out of date"));
        }
        let mut tx = world.begin(1);
        tx.set(world, p, new)?;
        if let Some(plant) = extra.plant {
            let detail = plant.detail(new.fg.0.into());
            tx.set_detail(world, p, Some(detail))?;
        }
        let mut area = None;
        if let Some(mut words) = extra.words {
            if let Words::Lock(new) = &mut words {
                Self::lockable(world, account, p)?;
                let most = super::locks::size(new_raw);
                new.tiles = world.reach(p, most, new.skips_air)?;
                area = Some(new.clone());
            }
            tx.set_detail(world, p, Some(words.detail()))?;
        }
        // The caller has checked reach, protection and occupancy.
        let mut edit = world.stage(&tx, Authority::Server)?;
        let mut seen = Vec::new();
        if let Some((ground, leaves)) = ground {
            let all = (world, &state.economy, &self.catalog);
            let laid = ground::lay_out(all, &mut items, ground, leaves)?;
            if let Some(places) = laid.0 {
                world.join_ground(&mut edit, places)?;
            }
            seen = laid.1;
        }
        let prepared = state.economy.prepare_terrain(items, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).expect("checked above");
        live.world.apply_edit(&edit)?;
        Ok(Moved {
            seen,
            count: 0,
            purse: None,
            area,
            ticket,
        })
    }
    /// Spends a tool on a tile. `was` is the tile that the caller saw. Whether the player may do
    /// this is checked for looks only, because anyone may help a tree.
    pub async fn touch_later(
        &self,
        account: AccountId,
        id: &WorldId,
        ((x, y), was): ((u32, u32), TileCell),
        tool: Option<u16>,
        touch: Touch,
    ) -> ComfortResult<(u64, TileCell)> {
        let gone = || ComfortError::conflict("It is gone.");
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        let tile = world.tile(p).filter(|t| comfort_world::cell(*t) == was);
        let mut tile = tile.ok_or_else(gone)?;
        let mut tx = world.begin(1);
        match touch {
            Touch::Looks(flags) => {
                world.check_action(account, WorldAction::ModifyObjects, Some(p))?;
                tile.flags = flags;
                tx.set(world, p, tile)?;
            }
            Touch::Grows(seed, plant) => tx.set_detail(world, p, Some(plant.detail(seed)))?,
        }
        let edit = world.stage(&tx, Authority::Server)?;
        let all = state.economy.containers();
        let mut items = all.begin();
        if let Some(tool) = tool {
            items.remove(all, bag, item(tool.into()), 1)?;
        }
        let prepared = state.economy.prepare_terrain(items, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok((ticket, comfort_world::cell(tile)))
    }
    /// Tiles that burn in a world.
    pub async fn fires(&self, id: &WorldId) -> usize {
        let state = self.state.lock().await;
        let Some(world) = state.worlds.get(id).map(|live| &live.world) else {
            return 0;
        };
        let tiles = world.grid().iter();
        tiles.filter(|t| super::decor::burns(t.1.flags)).count()
    }

    /// Whether a player may do something with a tile, before anything changes.
    pub async fn may(
        &self,
        account: AccountId,
        id: &WorldId,
        action: WorldAction,
        (x, y): (u32, u32),
    ) -> ComfortResult<()> {
        let state = self.state.lock().await;
        let live = state.worlds.get(id);
        let world = &live
            .ok_or_else(|| ComfortError::not_found("live world"))?
            .world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        world.check_action(account, action, Some(p))
    }

    /// Writes on a sign or door of the given kind, or turns a switch, which can open the way. Returns its tile and the batch, or nothing if it
    /// says that already.
    pub async fn write_later(
        &self,
        account: AccountId,
        id: &WorldId,
        ((x, y), raw): ((u32, u32), u32),
        words: &Words,
    ) -> ComfortResult<Option<(TileCell, u64)>> {
        words.check()?;
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let gone = || {
            ComfortError::conflict(match words {
                Words::Sign(_) => "The sign is gone.",
                Words::Passage(_) => "The door is gone.",
                Words::Switch(_) | Words::Steam(_) => "The switch is gone.",
                Words::Sky(_) => "The machine is gone.",
                Words::Board(_) => "The board is gone.",
                Words::Dice(_) => "The dice is gone.",
                Words::Case(_)
                | Words::Vend(_)
                | Words::Locker(_)
                | Words::Oven(_)
                | Words::Lock(_)
                | Words::Sewing(_)
                | Words::Tank(_)
                | Words::Forge(_)
                | Words::Worm(_)
                | Words::Cage(_)
                | Words::Trainer(_) => "It is gone.",
            })
        };
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        world.check_action(account, WorldAction::ModifyObjects, Some(p))?;
        let tile = world.tile(p).filter(|t| u32::from(t.fg.0) == raw);
        let mut tile = tile.ok_or_else(gone)?;
        let old = world.detail(p).and_then(Words::read).ok_or_else(gone)?;
        // Goods only move together with their list.
        if matches!(
            words,
            Words::Case(_)
                | Words::Vend(_)
                | Words::Locker(_)
                | Words::Oven(_)
                | Words::Lock(_)
                | Words::Sewing(_)
                | Words::Tank(_)
                | Words::Forge(_)
                | Words::Worm(_)
                | Words::Cage(_)
                | Words::Trainer(_)
        ) {
            return Err(gone());
        }
        if std::mem::discriminant(&old) != std::mem::discriminant(words) {
            return Err(gone());
        }
        let mut words = words.clone();
        if let (Words::Passage(new), Words::Passage(old)) = (&mut words, &old) {
            // Whoever changes something else does not see the password.
            if new.password.is_empty() {
                new.password.clone_from(&old.password);
            }
        }
        let words = &words;
        if old == *words {
            return Ok(None);
        }
        if let Words::Passage(door) = words {
            // With two of them nobody could tell where a door leads.
            if Self::found(world, &door.id).is_some_and(|other| other != p) {
                return Err(ComfortError::conflict("Another door here has this ID."));
            }
        }
        let on = match words {
            Words::Switch(on) => Some(on),
            Words::Steam(steam) => Some(&steam.on),
            _ => None,
        };
        if let (Some(on), Some(block)) = (on, super::blocks::find(raw)) {
            tile.flags = super::decor::keeps(tile.flags, block.kind.flags(*on));
        }
        // A world has one weather, so the machine before this one stops with the same entry.
        let makes_weather = matches!(words, Words::Sky(_)) || super::blocks::weather(raw).is_some();
        let stops = match words.is_on() && makes_weather {
            true => Self::weathers(world)
                .filter(|(other, _)| *other != p)
                .filter_map(|(other, words)| Some((other, words.turned(0)?)))
                .collect(),
            false => Vec::new(),
        };
        Ok(Some(self.keep(state, id, (p, tile), (words, &stops))?))
    }
    /// Does something with a board or mailbox. Returns its tile, the batch and what is on it
    /// now, or nothing if that changes nothing.
    pub async fn board_later(
        &self,
        account: AccountId,
        id: &WorldId,
        at: ((u32, u32), u32),
        act: &Act,
    ) -> ComfortResult<Option<(TileCell, u64, Board)>> {
        let step = |words, may| match words {
            Words::Board(old) => {
                let new = old.after(account, may, act)?;
                Ok((new != old).then(|| (Words::Board(new.clone()), new)))
            }
            _ => Err(ComfortError::conflict("It is gone.")),
        };
        self.visit_later(account, id, at, step).await
    }
    /// The same with a dice. Returns what it knew before and what it knows now.
    pub async fn dice_later(
        &self,
        account: AccountId,
        id: &WorldId,
        at: ((u32, u32), u32),
        act: &dice::Act,
    ) -> ComfortResult<Option<(TileCell, u64, Dice, Dice)>> {
        let step = |words, may| match words {
            Words::Dice(old) => {
                let new = old.after(account, may, act)?;
                Ok((new != old).then(|| (Words::Dice(new.clone()), (old, new))))
            }
            _ => Err(ComfortError::conflict("It is gone.")),
        };
        let done = self.visit_later(account, id, at, step).await?;
        Ok(done.map(|(cell, ticket, (old, new))| (cell, ticket, old, new)))
    }
    /// Changes what a tile knows for somebody who need not have rights here. `step` hears what it
    /// knows and whether they may change objects, and decides. Without a result nothing changes.
    async fn visit_later<T>(
        &self,
        account: AccountId,
        id: &WorldId,
        ((x, y), raw): ((u32, u32), u32),
        step: impl FnOnce(Words, bool) -> ComfortResult<Option<(Words, T)>>,
    ) -> ComfortResult<Option<(TileCell, u64, T)>> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let gone = || ComfortError::conflict("It is gone.");
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        let tile = world.tile(p).filter(|t| u32::from(t.fg.0) == raw);
        let tile = tile.ok_or_else(gone)?;
        let old = world.detail(p).and_then(Words::read).ok_or_else(gone)?;
        let may = world.check_action(account, WorldAction::ModifyObjects, Some(p));
        if may.is_err() {
            // Banned from the world while the page was open.
            world.access().require(account, Access::Visit)?;
        }
        let Some((words, result)) = step(old, may.is_ok())? else {
            return Ok(None);
        };
        let (cell, ticket) = self.keep(state, id, (p, tile), (&words, &[]))?;
        Ok(Some((cell, ticket, result)))
    }
    /// Changes a tile and what it knows, in the next batch. The caller has checked everything.
    fn keep(
        &self,
        state: &mut State,
        id: &WorldId,
        (p, tile): (TilePos, Tile),
        (words, stops): (&Words, &[(TilePos, Words)]),
    ) -> ComfortResult<(TileCell, u64)> {
        let gone = || ComfortError::not_found("live world");
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let mut tx = world.begin(1 + stops.len());
        tx.set(world, p, tile)?;
        tx.set_detail(world, p, Some(words.detail()))?;
        for (other, off) in stops {
            tx.set_detail(world, *other, Some(off.detail()))?;
        }
        let edit = world.stage(&tx, Authority::Server)?;
        let nothing = state.economy.containers().begin();
        let prepared = state.economy.prepare_terrain(nothing, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok((comfort_world::cell(tile), ticket))
    }
    /// Weather machines that are on, with what they know.
    fn weathers(world: &World) -> impl Iterator<Item = (TilePos, Words)> + '_ {
        let all = world.details().iter();
        let on = all.filter(|(_, d)| {
            d.data.get("switch").is_some_and(|s| s == "on") || d.data.contains_key("sky")
        });
        on.filter_map(|(p, d)| {
            let raw = world.tile(*p)?.fg.0;
            let words = Words::read(d).filter(Words::is_on)?;
            let makes = super::sky::form(raw.into()).is_some()
                || super::blocks::weather(raw.into()).is_some();
            makes.then_some((*p, words))
        })
    }
    /// The weather of a world. Zero is the ordinary one.
    pub async fn sky(&self, id: &WorldId, now: u64) -> super::sky::Air {
        let state = self.state.lock().await;
        let Some(world) = state.worlds.get(id).map(|live| &live.world) else {
            return Default::default();
        };
        let raw = |p: &TilePos| world.tile(*p).map_or(0, |t| u32::from(t.fg.0));
        let Some((p, words)) = Self::weathers(world).next() else {
            return Default::default();
        };
        match (words, super::sky::form(raw(&p))) {
            (Words::Sky(sky), Some(form)) => {
                let switches = world.details().iter();
                let switches = switches.filter(|(_, d)| d.data.contains_key("switch"));
                let plain = switches.filter_map(|(p, _)| super::blocks::weather(raw(p)));
                sky.air(form, &plain.collect::<Vec<_>>(), now)
            }
            _ => super::sky::Air {
                number: super::blocks::weather(raw(&p)).unwrap_or(0),
                ..Default::default()
            },
        }
    }
    /// The door or marker with an ID. Without one there is nothing to find.
    fn found(world: &World, id: &str) -> Option<TilePos> {
        let is = |d: &TileDetail| {
            d.data.contains_key("door") && d.data.get("id").is_some_and(|i| i == id)
        };
        let mut all = world.details().iter();
        all.find(|(_, d)| !id.is_empty() && is(d)).map(|(p, _)| *p)
    }
    pub async fn landing(&self, id: &WorldId, door: &str) -> Option<(u32, u32)> {
        let state = self.state.lock().await;
        let p = Self::found(&state.worlds.get(id)?.world, door)?;
        Some((p.x as u32, p.y as u32))
    }
    /// All signs and doors of a world and what they know.
    pub async fn all_words(&self, id: &WorldId) -> Vec<((u32, u32), Words)> {
        let state = self.state.lock().await;
        let details = state.worlds.get(id).map(|live| live.world.details().iter());
        let sign =
            |(p, d): (&TilePos, &TileDetail)| Some(((p.x as u32, p.y as u32), Words::read(d)?));
        details.into_iter().flatten().filter_map(sign).collect()
    }
    pub async fn words(&self, id: &WorldId, (x, y): (u32, u32)) -> Option<Words> {
        let state = self.state.lock().await;
        let p = TilePos::new(x.try_into().ok()?, y.try_into().ok()?);
        Words::read(state.worlds.get(id)?.world.detail(p)?)
    }
    /// What is in a tile, for undoing an edit elsewhere.
    pub async fn tile(&self, id: &WorldId, (x, y): (u32, u32)) -> Option<TileCell> {
        let state = self.state.lock().await;
        let p = TilePos::new(x.try_into().ok()?, y.try_into().ok()?);
        let tile = state.worlds.get(id)?.world.tile(p)?;
        Some(comfort_world::cell(tile))
    }

    /// All trees and providers of a world, with their seed or block.
    pub async fn plants(&self, id: &WorldId) -> Vec<((u32, u32), u32, Plant)> {
        let state = self.state.lock().await;
        let Some(live) = state.worlds.get(id) else {
            return Vec::new();
        };
        let details = live.world.details().iter();
        details
            .filter_map(|(p, d)| {
                let seed = live.world.tile(*p)?.fg.0.into();
                Some(((p.x as u32, p.y as u32), seed, Plant::read(d)?))
            })
            .collect()
    }
    /// A tree and its seed, or a provider.
    pub async fn plant(&self, id: &WorldId, (x, y): (u32, u32)) -> Option<(u32, Plant)> {
        let state = self.state.lock().await;
        let p = TilePos::new(x.try_into().ok()?, y.try_into().ok()?);
        let world = &state.worlds.get(id)?.world;
        Some((world.tile(p)?.fg.0.into(), Plant::read(world.detail(p)?)?))
    }

    /// Whether a world can be entered without creating it first.
    pub async fn knows(&self, id: &WorldId) -> bool {
        self.state.lock().await.worlds.contains_key(id)
    }

    /// Begins to generate and store a world for its first visitor, who becomes the
    /// owner of a private one. Returns false if that has to be tried again later.
    /// [`Self::created`] tells when it is done. One world is only made once.
    pub async fn create_later(
        &self,
        id: &WorldId,
        size: (u32, u32),
        owner: Option<AccountId>,
    ) -> ComfortResult<bool> {
        let mut state = self.state.lock().await;
        if state.births.contains_key(id) || state.worlds.contains_key(id) {
            return Ok(true);
        }
        if state.failed {
            return Err(ComfortError::storage("ledger needs a restart"));
        }
        if state.worlds.len() + state.births.len() >= MAX_WORLDS {
            return Err(ComfortError::limit_exceeded("too many worlds"));
        }
        if state.births.len() >= MAX_BIRTHS {
            return Ok(false);
        }
        let name = id.clone();
        let shape = generated::Shape::of(self.options.features, self.options.blocks, size);
        let task = self.background(move |runtime, backend| {
            runtime.block_on(create(backend, &name, size, shape, owner))
        });
        state.births.insert(id.clone(), task);
        Ok(true)
    }

    /// Worlds that were created since the last call, with their owners, and those
    /// that could not be. Only waits if told to.
    pub async fn created(&self, wait: bool) -> Vec<(WorldId, ComfortResult<Option<AccountId>>)> {
        let mut state = self.state.lock().await;
        let mut done = Vec::new();
        for id in state.births.keys().cloned().collect::<Vec<_>>() {
            let task = state.births.get_mut(&id).expect("listed above");
            if !wait && !task.is_finished() {
                continue;
            }
            let result = outcome(task).await;
            state.births.remove(&id);
            let result = result.map(|(world, version)| {
                let (owner, saved) = (world.access().owner(), world.revision());
                let live = Live {
                    world,
                    version,
                    saved,
                };
                state.worlds.insert(id.clone(), live);
                owner
            });
            done.push((id, result));
        }
        done
    }

    /// Makes a world available to the engine. Never waits for the disk.
    pub async fn enter(
        &self,
        engine: &mut EngineState,
        id: &WorldId,
        owner: Option<AccountId>,
    ) -> ComfortResult<()> {
        if engine.worlds.contains_key(id) {
            return Ok(());
        }
        #[cfg(test)]
        if !self.knows(id).await {
            self.create_later(id, Self::size(engine), owner).await?;
            for (_, result) in self.created(true).await {
                result?;
            }
        }
        #[cfg(not(test))]
        let _ = owner;
        let state = self.state.lock().await;
        let live = state.worlds.get(id);
        let live = live.ok_or_else(|| ComfortError::not_found("stored world"))?;
        let published = comfort_world::publish(&live.world, engine);
        if published.is_err() {
            engine.worlds.remove(id);
        }
        published
    }
    /// Tiles of a new world.
    pub fn size(engine: &EngineState) -> (u32, u32) {
        let c = &engine.config.world;
        let side = |chunks: u16| u32::from(chunks) * u32::from(c.chunk_size);
        (side(c.default_width_chunks), side(c.default_height_chunks))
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
    pub async fn groups(&self) -> ComfortResult<(Groups, Version)> {
        self.repo().load_groups().await
    }
    pub async fn calendar(&self) -> ComfortResult<(crate::events::Calendar, Version)> {
        self.repo().load_calendar().await
    }
    pub async fn guild_league(&self) -> ComfortResult<(GuildLeague, Version)> {
        self.repo().load_guild_league().await
    }
    pub async fn progress_of_all(&self) -> ComfortResult<(crate::gameplay::Progress, Version)> {
        self.repo().load_progress().await
    }
    pub async fn quests(&self) -> ComfortResult<(crate::gameplay::QuestLogs, Version)> {
        self.repo().load_quests().await
    }
    pub async fn feats(&self) -> ComfortResult<(super::achievements::Feats, Version)> {
        <super::achievements::Feats as records::Record>::load(&self.repo()).await
    }
    pub async fn diaries(&self) -> ComfortResult<(super::diary::Diaries, Version)> {
        <super::diary::Diaries as records::Record>::load(&self.repo()).await
    }
    /// Spliced trees in all stored worlds, to recover discoveries after a crash.
    pub async fn splices(&self) -> Vec<(AccountId, u32, (u32, u32))> {
        let state = self.settled().await;
        let mut found = Vec::new();
        for live in state.worlds.values() {
            for (p, detail) in live.world.details() {
                let Some(plant) = Plant::read(detail) else {
                    continue;
                };
                if let (Some(tile), Some((a, b, by))) = (live.world.tile(*p), plant.splice) {
                    found.push((by, tile.fg.0.into(), (a, b)));
                }
            }
        }
        found
    }
    pub async fn looks(&self) -> ComfortResult<(crate::inventory::Looks, Version)> {
        self.repo().load_looks().await
    }
    pub async fn kennels(&self) -> ComfortResult<(crate::inventory::Kennels, Version)> {
        self.repo().load_kennels().await
    }
    pub async fn moderation(&self) -> ComfortResult<(Moderation, Version)> {
        self.repo().load_moderation().await
    }
    /// Begins to write a record, or only to read it, see [`records::attempt`].
    pub fn write<T: records::Record>(
        &self,
        value: Option<T>,
        version: Version,
    ) -> Task<records::Stored<T>> {
        self.background(move |runtime, backend| {
            let repo = Repository::new(backend.kv());
            runtime.block_on(records::attempt(&repo, value, version))
        })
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
        if state.flight.as_ref().is_some_and(Flight::is_finished) {
            let _ = self.advance_flight(state).await;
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

    /// Call it between steps. Does the same as [`Self::work`] if changes have waited
    /// long enough, so that players need not wait for the next step.
    pub async fn hurry(&self, now: u64) -> ComfortResult<()> {
        let due = {
            let state = self.state.lock().await;
            state.flight.is_none() && state.batch.is_some() && state.since.elapsed() >= self.collect
        };
        match due {
            true => self.work(now).await,
            false => Ok(()),
        }
    }

    /// Begins the next piece of upkeep. Memory includes the batch that is being
    /// written, so copies of it may only be stored `after` that batch.
    fn upkeep(&self, state: &mut State, now: u64, after: Option<oneshot::Receiver<()>>) {
        let upkeep = self.upkeep.clone();
        // The lock comes last, because a failed batch needs it to finish.
        let ready = move || match after.map(oneshot::Receiver::blocking_recv) {
            Some(Err(_)) => Err(ComfortError::storage("the edits were not stored")),
            _ => Ok(upkeep.blocking_lock_owned()),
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
                    let _quiet = ready()?;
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
                    let _quiet = ready()?;
                    runtime.block_on(Repository::new(backend.kv()).snapshot_economy(&copy))
                });
                state.chore = Some(Chore::Economy { revision, task });
                return;
            }
            state.trim_to = round.from.min(state.snapshot);
            state.round = None;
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
                let _quiet = ready()?;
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

    /// Folds everything and waits until the database is closed. Without it the next start
    /// only takes longer.
    pub async fn shut(self) -> ComfortResult<()> {
        let result = self.close().await;
        if let Some(Backend::Redb(store)) = Arc::into_inner(self.backend) {
            store.shutdown().await?;
        }
        result
    }

    /// Folds everything on shutdown. Skipping it loses nothing but time.
    pub async fn close(&self) -> ComfortResult<()> {
        // A world whose creation failed is simply not there.
        drop(self.created(true).await);
        let mut state = self.settled().await;
        if state.failed {
            return Err(ComfortError::storage("ledger was not folded"));
        }
        self.fold(&mut state).await
    }
}

async fn recover(backend: &Backend, market: bool) -> ComfortResult<Recovered> {
    Repository::new(backend.kv())
        .recover(currencies(market)?, &catalog()?)
        .await
}

async fn read(backend: &Backend, recovered: &Recovered, id: &WorldId) -> ComfortResult<Live> {
    let (mut world, version) = Repository::new(backend.kv())
        .load_world(id)
        .await?
        .ok_or_else(|| ComfortError::not_found("stored world"))?;
    let saved = world.revision();
    recovered.replay(&mut world)?;
    crate::entities::check(&world, &recovered.economy)?;
    Ok(Live {
        world,
        version,
        saved,
    })
}

/// What became of an entry after an error.
enum Fate {
    Stored(Box<Recovered>),
    /// It is not stored and never will be.
    Refused(Box<Recovered>),
}

/// Finds out whether an entry was stored. A write that ran out of time may still
/// arrive, so finding nothing proves nothing. An empty entry with the same number
/// does, because each number can be written once. An error means nobody knows.
async fn resolve(backend: &Backend, market: bool, entry: &JournalEntry) -> ComfortResult<Fate> {
    let mut fence = None;
    for _ in 0..3 {
        let mut found = Box::new(recover(backend, market).await?);
        if found.last.as_ref() == Some(entry) {
            return Ok(Fate::Stored(found));
        }
        // The answer to the fence may have been lost as well.
        if fence.is_some() && found.last == fence {
            return Ok(Fate::Refused(found));
        }
        if found.economy.revision() + 1 != entry.sequence {
            return Err(ComfortError::storage("journal does not match"));
        }
        let nothing = found.economy.containers().begin();
        let prepared = found.economy.prepare_items(nothing)?;
        let empty = prepared.journal();
        let stored = Repository::new(backend.kv())
            .commit(&mut found.economy, prepared)
            .await;
        if stored.is_ok() {
            found.last = Some(empty);
            return Ok(Fate::Refused(found));
        }
        fence = Some(empty);
    }
    Err(ComfortError::storage("result of a write is unknown"))
}

/// Generates a world and stores it. A world that is already there, for example
/// because an earlier attempt succeeded without an answer, is used as it is.
async fn create(
    backend: &Backend,
    id: &WorldId,
    (width, height): (u32, u32),
    shape: generated::Shape,
    owner: Option<AccountId>,
) -> ComfortResult<(World, Version)> {
    let mut world = generated::make(id, width, height, shape)?;
    if let Some(owner) = owner {
        world.claim(owner)?;
    }
    let repo = Repository::new(backend.kv());
    match repo.save_world(&world, Version::NEW).await {
        Ok(version) => {
            world.mark_saved();
            Ok((world, version))
        }
        Err(error) => repo.load_world(id).await?.ok_or(error),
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

/// Everything a ledger holds, for people and for comparing two of them.
async fn audit(ledger: &Ledger) -> ComfortResult<String> {
    use std::fmt::Write;
    let state = ledger.state.lock().await;
    let e = &state.economy;
    // Recovery has already failed if either total did not match.
    let mut out = format!(
        "revision {}, gems issued {}, reconciled\n",
        e.revision(),
        e.wallets().issued(&credit())
    );
    let grounds = |c: &&Container| c.kind() != ContainerKind::World;
    for c in e.containers().iter().filter(grounds) {
        let owner = c.owner().map_or(0, AccountId::get);
        let credits = c.owner().map_or(0, |a| e.balance(a, &credit()));
        let _ = writeln!(
            out,
            "account {owner}: {credits} gems, bag {:?}",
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
        for l in crate::entities::lying(&l.world, e)? {
            let _ = writeln!(
                out,
                "  pile {} of {} items {} at {}, {}",
                l.pile,
                l.count,
                l.item.get(),
                l.x,
                l.y
            );
        }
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
    /// The worker dies with 6. With 7 a write is reported as failed and arrives
    /// before the next one, with 8 only once [`Faulty::arrive`] is called.
    pub(super) struct Faulty(
        pub WalStorage,
        pub AtomicU8,
        pub std::sync::Mutex<Vec<Late>>,
    );
    type Late = (String, String, bytes::Bytes, Option<VersionToken>);
    impl Faulty {
        /// Late writes reach the store. Tells how many of them it accepted.
        pub async fn arrive(&self) -> usize {
            let late = std::mem::take(&mut *self.2.lock().unwrap());
            let mut accepted = 0;
            for (ns, key, value, expected) in late {
                let actor = StorageActor::System;
                let put = self.0.put_cas(actor, &ns, &key, value, expected).await;
                accepted += usize::from(put.is_ok());
            }
            accepted
        }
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
                if fault == 0 && !self.2.lock().unwrap().is_empty() {
                    self.arrive().await;
                }
                // The hundreds select what fails: the journal or documents.
                let hit = match fault / 100 {
                    0 => ns == "journal",
                    2 => ns == "world",
                    _ => ns.starts_with("kelp-"),
                };
                if fault == 0 || fault == 9 || !hit {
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
                    return self.put_cas(actor, ns, key, value, expected).await;
                }
                assert_ne!(kind, 6, "the worker dies as planned");
                if kind >= 7 {
                    let late = (ns.to_owned(), key.to_owned(), value, expected);
                    self.2.lock().unwrap().push(late);
                    // 9 only marks that late writes are not to arrive by themselves.
                    self.1.store(if kind == 7 { 0 } else { 9 }, Relaxed);
                    return lost();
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
        let store = Faulty(
            WalStorage::in_memory(),
            AtomicU8::new(0),
            Default::default(),
        );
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
        pub async fn open(&self) -> Ledger {
            self.open_with(Options::default()).await
        }
        pub async fn open_with(&self, options: Options) -> Ledger {
            // The thread of a ledger that was just dropped may still hold the file.
            // Closing syncs, which takes seconds while other tests do the same.
            for _ in 0..3_000 {
                if let Ok(backend) = database::open(&self.0).await {
                    return Ledger::start(backend, options).await.unwrap();
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("{:?}", database::open(&self.0).await.err())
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
            goods: vec![(2, dirt), (10, rock)],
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
        let row = history.rows[0];
        assert_eq!((*credits, row.cost), (85, 15));
        assert_eq!(row.goods[..2], [(10, 5), (0, 0)]);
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
    async fn blocks_and_walls_move_between_an_old_bag_and_a_world() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let (a, id) = (who(1), WorldId::parse("BUILD1")?);
        // A bag as builds with four items made it, already full.
        {
            let mut state = ledger.state.lock().await;
            let (_, small) = state.economy.prepare_container(|id| {
                Ok(Container::new(id, ContainerKind::Backpack, 4)?.owned_by(a))
            })?;
            ledger.absorb(&mut state, small)?;
        }
        ledger.purchase(a, order(1, 5, 5, 1)).await?;
        let goods = |page, id| Order {
            goods: vec![(id, 2), (0, 0)],
            ..order(page, 0, 0, 1)
        };
        for (page, id) in [(2, 100), (3, 52)] {
            let done = ledger.purchase(a, goods(page, id)).await?;
            assert!(matches!(done, Purchase::Done { .. }), "{done:?}");
        }
        let mut engine = ComfortEngine::new(Default::default())?;
        ledger.enter(engine.state_mut(), &id, None).await?;
        let bag = |wood: u16, wall: u16| -> Bag {
            let all = [(2, 5), (10, 5), (18, 1), (32, 1), (52, wall), (100, wood)];
            all.into_iter().filter(|(_, n)| *n > 0).collect()
        };
        let block = |raw| super::super::blocks::find(raw).unwrap();
        let wall = block(52).placed(TileCell::AIR).unwrap();
        let both = block(100).placed(wall).unwrap();
        let at = (0, 0);
        assert_eq!(ledger.tile(&id, at).await, Some(TileCell::AIR));
        ledger.edit(a, &id, at, wall, &bag(2, 1)).await?;
        ledger.edit(a, &id, at, both, &bag(1, 1)).await?;
        // A wall that nobody gets back would be lost.
        assert!(ledger
            .edit(a, &id, at, TileCell::AIR, &bag(2, 1))
            .await
            .is_err());
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!(ledger.tile(&id, at).await, Some(both));
        assert_eq!(ledger.bag(a).await?.0, bag(1, 1));
        ledger.edit(a, &id, at, wall, &bag(2, 1)).await?;
        ledger.edit(a, &id, at, TileCell::AIR, &bag(2, 2)).await?;
        assert_eq!(ledger.bag(a).await?.2.rows[0].goods[..2], [(52, 2), (0, 0)]);
        Ok(())
    }

    #[tokio::test]
    async fn trees_survive_a_restart_and_a_harvest_happens_once() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let (a, id, at) = (who(1), WorldId::parse("FARM1")?, (0, 0));
        ledger.purchase(a, order(1, 5, 0, 1)).await?;
        let mut engine = ComfortEngine::new(Default::default())?;
        ledger.enter(engine.state_mut(), &id, None).await?;
        let bag = |dirt: u16, seeds: u16| -> Bag {
            let all = [(2, dirt), (3, seeds), (18, 1), (32, 1)];
            all.into_iter().filter(|(_, n)| *n > 0).collect()
        };
        let cell = |raw| TileCell {
            fg_raw: raw,
            ..TileCell::AIR
        };
        let leaves = |goods: &[(u32, u32)]| Extra {
            leaves: Some(
                goods
                    .iter()
                    .map(|(raw, count)| Left {
                        raw: *raw,
                        count: *count,
                        at: (8, 8),
                    })
                    .collect(),
            ),
            ..Extra::default()
        };
        let plant = Plant {
            at: 7,
            fruit: 3,
            spliced: true,
            splice: None,
        };
        let sow = Extra {
            spends: Some(3),
            plant: Some(plant),
            ..Extra::default()
        };
        let here = crate::base::Vec2::new(0.5, 0.5);
        ledger.edit(a, &id, at, cell(2), &bag(4, 0)).await?;
        // A broken block goes to the ground and not into the bag.
        let left = leaves(&[(2, 1), (3, 1)]);
        let broken = ledger
            .change_later(a, &id, at, cell(0), &bag(4, 0), left)
            .await?;
        assert_eq!(broken.seen.len(), 2);
        for pile in [1, 2] {
            ledger.pick_later(a, &id, pile, here).await?;
        }
        ledger
            .change_later(a, &id, at, cell(3), &bag(5, 0), sow.clone())
            .await?;
        // A seed that is not in the bag cannot be planted, and nothing changes.
        let place = (1, 0);
        assert!(ledger
            .change_later(a, &id, place, cell(3), &bag(5, 0), sow)
            .await
            .is_err());
        ledger.store_edits().await;
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!(ledger.plants(&id).await, [(at, 3, plant)]);
        assert_eq!(ledger.plant(&id, place).await, None);
        // The bag has to be what the caller thinks it is.
        let fruit = leaves(&[(2, 3)]);
        assert!(ledger
            .change_later(a, &id, at, cell(0), &bag(8, 0), fruit.clone())
            .await
            .is_err());
        assert!(ledger.lying(&id).await?.is_empty());
        ledger
            .change_later(a, &id, at, cell(0), &bag(5, 0), fruit)
            .await?;
        ledger.store_edits().await;
        drop(ledger);
        let ledger = dir.open().await;
        assert!(ledger.plants(&id).await.is_empty());
        assert_eq!(ledger.lying(&id).await?[0].count, 3);
        ledger.pick_later(a, &id, 3, here).await?;
        assert_eq!(ledger.bag(a).await?.0, bag(8, 0));
        Ok(())
    }

    #[tokio::test]
    async fn signs_keep_their_text_until_they_are_broken() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open().await;
        let (a, id, at) = (who(1), WorldId::parse("SIGNS1")?, (0, 0));
        ledger.purchase(a, order(1, 5, 0, 1)).await?;
        let mut engine = ComfortEngine::new(Default::default())?;
        ledger.enter(engine.state_mut(), &id, Some(a)).await?;
        let bag = |dirt: u16| vec![(2, dirt), (18, 1), (32, 1)];
        let cell = |raw| TileCell {
            fg_raw: raw,
            ..TileCell::AIR
        };
        let says = |text: &str| Words::Sign(text.into());
        // What it looks like does not matter to the ledger.
        let new = Extra {
            words: Some(says("")),
            ..Extra::default()
        };
        ledger
            .change_later(a, &id, at, cell(2), &bag(4), new)
            .await?;
        assert_eq!(ledger.words(&id, at).await, Some(says("")));
        let long = "x".repeat(129);
        let ledger_ = &ledger;
        let world = &id;
        let write = |who, raw, text: &str| {
            let words = says(text);
            async move { ledger_.write_later(who, world, (at, raw), &words).await }
        };
        let done = write(a, 2, "Mind the lava|").await?;
        assert!(done.is_some_and(|(there, _)| there.fg_raw == 2));
        assert!(write(a, 2, "Mind the lava|").await?.is_none());
        assert!(write(a, 10, "another block").await.is_err());
        assert!(write(a, 2, "two\nlines").await.is_err());
        assert!(write(a, 2, &long).await.is_err());
        let stranger = write(who(2), 2, "mine now").await.unwrap_err();
        assert_eq!(stranger.kind(), crate::base::ErrorKind::Forbidden);
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!(ledger.all_words(&id).await, [(at, says("Mind the lava|"))]);
        // A wall behind it leaves the text alone.
        let behind = TileCell {
            bg_raw: 2,
            ..cell(2)
        };
        ledger.edit(a, &id, at, behind, &bag(3)).await?;
        assert!(ledger.words(&id, at).await.is_some());
        ledger.edit(a, &id, at, cell(0), &bag(5)).await?;
        assert!(ledger.all_words(&id).await.is_empty());
        // A switch keeps its state, and is no sign.
        let new = Extra {
            words: Some(Words::Switch(false)),
            ..Extra::default()
        };
        ledger
            .change_later(a, &id, at, cell(2), &bag(4), new)
            .await?;
        let on = Words::Switch(true);
        let turn = |who| ledger.write_later(who, &id, (at, 2), &on);
        assert_eq!(turn(who(2)).await.unwrap_err().kind(), stranger.kind());
        assert!(turn(a).await?.is_some() && turn(a).await?.is_none());
        let sign = ledger.write_later(a, &id, (at, 2), &says("no")).await;
        assert!(sign.is_err() && ledger.store_edits().await.is_empty());
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!(ledger.words(&id, at).await, Some(on));
        ledger.edit(a, &id, at, cell(0), &bag(5)).await?;
        let gone = ledger.write_later(a, &id, (at, 2), &says("too late")).await;
        assert!(gone.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn boards_keep_what_everyone_posts_until_they_are_broken() -> ComfortResult<()> {
        use super::super::boards::Post;
        let dir = Dir::new();
        let ledger = dir.open().await;
        let (a, b, id, at) = (who(1), who(2), WorldId::parse("BOARDS")?, (0, 0));
        ledger.purchase(a, order(1, 5, 0, 1)).await?;
        let mut engine = ComfortEngine::new(Default::default())?;
        ledger.enter(engine.state_mut(), &id, Some(a)).await?;
        let bag = |dirt: u16| vec![(2, dirt), (18, 1), (32, 1)];
        let cell = |raw| TileCell {
            fg_raw: raw,
            ..TileCell::AIR
        };
        let new = || Extra {
            words: Some(Words::Board(Board::new(true))),
            ..Extra::default()
        };
        ledger
            .change_later(a, &id, at, cell(2), &bag(4), new())
            .await?;
        let post = |by, text: &str| Post {
            by,
            name: "Somebody".into(),
            text: text.into(),
        };
        let (one, two) = (post(b, "from a visitor"), post(a, "to myself"));
        for (by, letter) in [(b, &one), (a, &two)] {
            let act = Act::Add(letter.clone());
            let done = ledger.board_later(by, &id, (at, 2), &act).await?;
            assert!(done.is_some());
        }
        // Visitors cannot clean up, and nobody writes a whole board at once.
        let clear = ledger.board_later(b, &id, (at, 2), &Act::Clear).await;
        assert_eq!(clear.unwrap_err().kind(), crate::base::ErrorKind::Forbidden);
        assert!(ledger
            .board_later(a, &id, (at, 10), &Act::Clear)
            .await
            .is_err());
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);
        let ledger = dir.open().await;
        let all = |posts| {
            Some(Words::Board(Board {
                posts,
                ..Board::new(true)
            }))
        };
        assert_eq!(
            ledger.words(&id, at).await,
            all(vec![one.clone(), two.clone()])
        );
        ledger
            .board_later(a, &id, (at, 2), &Act::Remove(one))
            .await?;
        assert_eq!(ledger.words(&id, at).await, all(vec![two]));
        // A new one in the same place knows nothing of the old letters.
        ledger.edit(a, &id, at, cell(0), &bag(5)).await?;
        assert!(ledger
            .board_later(a, &id, (at, 2), &Act::Clear)
            .await
            .is_err());
        ledger
            .change_later(a, &id, at, cell(2), &bag(4), new())
            .await?;
        assert_eq!(ledger.words(&id, at).await, all(Vec::new()));
        let nothing = ledger.board_later(a, &id, (at, 2), &Act::Clear).await?;
        assert!(nothing.is_none() && ledger.store_edits().await.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn doors_are_found_by_an_id_that_only_one_of_them_has(
    ) -> std::result::Result<(), Box<dyn std::error::Error>> {
        use super::super::passage::Passage;
        let dir = Dir::new();
        let ledger = dir.open().await;
        let a = who(1);
        ledger.purchase(a, order(1, 6, 0, 1)).await?;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let id = WorldId::parse("DOORS")?;
        ledger.enter(engine.state_mut(), &id, Some(a)).await?;
        let left = ledger.bag(a).await?.0;
        let (one, two) = ((5, 1), (7, 1));
        let door = |to: &str, id: &str| Words::Passage(Passage::new("", to, id, false));
        for (n, at) in [one, two].into_iter().enumerate() {
            let mut bag = left.clone();
            bag.iter_mut().find(|(i, _)| *i == 2).unwrap().1 -= 1 + n as u16;
            let cell = TileCell {
                fg_raw: 2,
                ..TileCell::AIR
            };
            let words = Some(door("", ""));
            let extra = Extra {
                words,
                ..Extra::default()
            };
            ledger.change_later(a, &id, at, cell, &bag, extra).await?;
        }
        assert_eq!(ledger.landing(&id, "").await, None);
        ledger
            .write_later(a, &id, (one, 2), &door("cove", "a1"))
            .await?;
        assert_eq!(ledger.landing(&id, "A1").await, Some(one));
        let same = ledger.write_later(a, &id, (two, 2), &door("", "A1")).await;
        assert_eq!(same.unwrap_err().kind(), crate::base::ErrorKind::Conflict);
        // Its own ID is no obstacle, and a door does not turn into a sign.
        ledger
            .write_later(a, &id, (one, 2), &door("reef", "a1"))
            .await?;
        let sign = Words::Sign("door?".into());
        assert!(ledger.write_later(a, &id, (one, 2), &sign).await.is_err());
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);
        let ledger = dir.open().await;
        assert_eq!(ledger.words(&id, one).await, Some(door("REEF", "A1")));
        Ok(())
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
        let report = inspect(&database::file(&dir.0)).await?;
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
            let store = Faulty(
                WalStorage::in_memory(),
                AtomicU8::new(0),
                Default::default(),
            );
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
            let store = Faulty(
                WalStorage::in_memory(),
                AtomicU8::new(0),
                Default::default(),
            );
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
            let store = Faulty(
                WalStorage::in_memory(),
                AtomicU8::new(0),
                Default::default(),
            );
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
        let options = Options::default();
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
            let bought = history.rows.iter().filter(|r| r.cost > 0).count();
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

    fn level(n: u64, level: crate::permissions::Access) -> crate::worlds::Policy {
        let target = who(n);
        crate::worlds::Policy::Access(crate::permissions::AccessChange::SetLevel { target, level })
    }
    /// A world of player 1, and 5 dirt for players 1 and 3.
    async fn owned(ledger: &Ledger) -> ComfortResult<WorldId> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let id = WorldId::parse("MINE")?;
        ledger.enter(engine.state_mut(), &id, Some(who(1))).await?;
        for n in [1, 3] {
            ledger.purchase(who(n), order(1, 5, 0, 1)).await?;
        }
        Ok(id)
    }
    async fn place(ledger: &Ledger, n: u64, id: &WorldId, x: u32, left: u16) -> ComfortResult<u64> {
        let bag = vec![(2, left), (18, 1), (32, 1)];
        let cell = TileCell::solid(item(2));
        ledger.edit_later(who(n), id, (x, 0), cell, &bag).await
    }
    /// What the listener does between two events, until nothing is undecided.
    async fn decide(ledger: &Ledger, below: u64) -> Vec<u64> {
        let mut lost = Vec::new();
        for _ in 0..5_000 {
            ledger.work(0).await.ok();
            let (decided, more) = ledger.progress().await;
            lost.extend(more);
            if decided >= below {
                return lost;
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        panic!("still undecided");
    }
    fn reopen(ledger: Ledger) -> Backend {
        Arc::try_unwrap(ledger.backend).ok().unwrap()
    }

    #[tokio::test]
    async fn a_write_that_arrives_late_is_kept_or_can_never_arrive() -> ComfortResult<()> {
        // Between the check and the fence, and after the fence.
        for (kind, kept) in [(7, true), (8, false)] {
            let ledger = Ledger::unreliable(Options::default()).await?;
            let id = owned(&ledger).await?;
            let ticket = place(&ledger, 1, &id, 5, 4).await?;
            ledger.fault(kind);
            let lost = decide(&ledger, ticket + 1).await;
            assert_eq!(lost.contains(&ticket), !kept);
            ledger.fault(0);
            let Backend::Faulty(store) = &*ledger.backend else {
                unreachable!()
            };
            assert_eq!(store.arrive().await, 0, "nothing is left to arrive");
            let dirt_left = if kept { 4 } else { 5 };
            assert_eq!(dirt(&ledger, 1).await, dirt_left);
            // Work goes on, and a restart agrees with what players were told.
            ledger.purchase(who(1), order(2, 1, 0, 1)).await?;
            let live = ledger.state.lock().await.economy.clone();
            let ledger = Ledger::start(reopen(ledger), Options::default()).await?;
            assert_eq!(ledger.state.lock().await.economy, live);
            let there = ledger.tile(&id, (5, 0)).await.unwrap().fg_raw;
            assert_eq!(there, if kept { 2 } else { 0 });
        }
        Ok(())
    }

    #[tokio::test]
    async fn what_a_lost_grant_allowed_is_lost_too_and_newer_state_stays() -> ComfortResult<()> {
        use crate::permissions::Access;
        let ledger = Ledger::unreliable(Options::default()).await?;
        let id = owned(&ledger).await?;
        ledger.fault(5);
        let (_, grant) = ledger
            .manage_later(who(1), &id, level(3, Access::Build))
            .await?;
        ledger.work(0).await?;
        // The guest builds while the grant is still being written.
        let built = place(&ledger, 3, &id, 7, 4).await?;
        assert_eq!(built, grant + 1);
        ledger.fault(1);
        assert_eq!(decide(&ledger, built + 1).await, [grant, built]);
        assert_eq!(dirt(&ledger, 3).await, 5);
        assert_eq!(ledger.tile(&id, (7, 0)).await.unwrap().fg_raw, 0);
        assert!(place(&ledger, 3, &id, 7, 4).await.is_err());
        // What happens afterwards is not touched by the rollback.
        let newer = place(&ledger, 1, &id, 8, 4).await?;
        assert!(decide(&ledger, newer + 1).await.is_empty());
        // A revocation counts at once, also while it is being written.
        ledger.manage(who(1), &id, level(3, Access::Build)).await?;
        ledger.fault(5);
        ledger
            .manage_later(who(1), &id, level(3, Access::Visit))
            .await?;
        ledger.work(0).await?;
        assert!(place(&ledger, 3, &id, 7, 4).await.is_err());
        ledger.fault(0);
        ledger.close().await?;
        let ledger = Ledger::start(reopen(ledger), Options::default()).await?;
        assert_eq!(ledger.tile(&id, (8, 0)).await.unwrap().fg_raw, 2);
        assert_eq!(ledger.tile(&id, (7, 0)).await.unwrap().fg_raw, 0);
        let land = ledger.land(&id).await.unwrap();
        assert_eq!(land.access.level(who(3)), Access::Visit);
        Ok(())
    }

    #[tokio::test]
    async fn a_stuck_disk_fills_a_bounded_queue_and_refuses_the_rest() -> ComfortResult<()> {
        let ledger = Ledger::unreliable(Options::default()).await?;
        let id = owned(&ledger).await?;
        ledger.fault(5);
        let first = place(&ledger, 1, &id, 5, 4).await?;
        ledger.work(0).await?;
        let begin = std::time::Instant::now();
        let mut accepted = 0;
        let refused = loop {
            let access = [
                crate::permissions::Access::Build,
                crate::permissions::Access::Visit,
            ][accepted % 2];
            match ledger.manage_later(who(1), &id, level(3, access)).await {
                Ok(_) => accepted += 1,
                Err(error) => break error,
            }
            ledger.work(0).await?;
        };
        assert_eq!(accepted, MAX_BATCH);
        assert_eq!(refused.kind(), comfort::prelude::ErrorKind::RateLimited);
        let order = ledger.purchase_later(who(3), order(2, 1, 0, 1)).await;
        assert!(order.is_err_and(|e| e.kind() == comfort::prelude::ErrorKind::RateLimited));
        assert!(begin.elapsed() < std::time::Duration::from_secs(20));
        ledger.fault(0);
        assert!(decide(&ledger, first + 2).await.is_empty());
        assert!(place(&ledger, 1, &id, 6, 3).await.is_ok(), "room again");
        assert!(ledger.store_edits().await.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn a_dead_worker_stops_changes_until_a_restart() -> ComfortResult<()> {
        let ledger = Ledger::unreliable(Options::default()).await?;
        let id = owned(&ledger).await?;
        let ticket = place(&ledger, 1, &id, 5, 4).await?;
        ledger.fault(6);
        assert_eq!(decide(&ledger, ticket + 1).await, [ticket]);
        ledger.fault(0);
        assert!(ledger.is_uncertain().await);
        assert!(place(&ledger, 1, &id, 6, 3).await.is_err());
        assert!(ledger.close().await.is_err());
        let ledger = Ledger::start(reopen(ledger), Options::default()).await?;
        assert_eq!(dirt(&ledger, 1).await, 5);
        assert!(place(&ledger, 1, &id, 6, 4).await.is_ok());
        Ok(())
    }

    #[tokio::test]
    async fn overlapping_purchases_cannot_overdraw_and_are_told_once() -> ComfortResult<()> {
        let ledger = Ledger::unreliable(Options::default()).await?;
        ledger.fault(5);
        let (a, first) = ledger.purchase_later(who(1), order(1, 5, 0, 60)).await?;
        ledger.work(0).await?;
        // The first one is still being written, and its money is gone already.
        let (b, none) = ledger.purchase_later(who(1), order(2, 5, 0, 60)).await?;
        assert!(matches!(a, Purchase::Done { credits: 40, .. }));
        assert_eq!((b, none), (Purchase::Poor, None));
        // The same order again waits for the same batch.
        let (again, same) = ledger.purchase_later(who(1), order(1, 5, 0, 60)).await?;
        assert_eq!((again, same), (a, first));
        let (_, second) = ledger.purchase_later(who(1), order(3, 5, 0, 40)).await?;
        ledger.fault(1);
        let lost = decide(&ledger, second.unwrap() + 1).await;
        assert_eq!(lost, [first.unwrap(), second.unwrap()]);
        assert!(ledger.progress().await.1.is_empty(), "told once");
        let (bag, credits, _) = ledger.bag(who(1)).await?;
        assert_eq!((credits, bag), (100, vec![(18, 1), (32, 1)]));
        Ok(())
    }

    #[tokio::test]
    async fn closing_stores_what_is_pending() -> ComfortResult<()> {
        let ledger = Ledger::unreliable(Options::default()).await?;
        let id = owned(&ledger).await?;
        place(&ledger, 1, &id, 5, 4).await?;
        ledger.work(0).await?;
        place(&ledger, 1, &id, 6, 3).await?;
        let new = WorldId::parse("NEW")?;
        assert!(ledger.create_later(&new, (100, 60), Some(who(3))).await?);
        ledger.close().await?;
        let ledger = Ledger::start(reopen(ledger), Options::default()).await?;
        assert!(ledger.owners().await.contains(&(new, who(3))));
        for x in [5, 6] {
            assert_eq!(ledger.tile(&id, (x, 0)).await.unwrap().fg_raw, 2);
        }
        Ok(())
    }

    #[tokio::test]
    async fn a_world_is_made_once_whatever_the_store_answers() -> ComfortResult<()> {
        // Stored, refused, stored without an answer, and no answer at all.
        for (kind, works) in [(0, true), (201, false), (212, true), (213, false)] {
            let ledger = Ledger::unreliable(Options::default()).await?;
            let id = WorldId::parse("NEW")?;
            let size = (100, 60);
            ledger.fault(kind);
            assert!(ledger.create_later(&id, size, Some(who(1))).await?);
            // A second visitor joins the same attempt and does not become the owner.
            assert!(ledger.create_later(&id, size, Some(who(2))).await?);
            let done = ledger.created(true).await;
            assert_eq!(done.len(), 1);
            assert_eq!(done[0].1.is_ok(), works, "{kind}");
            assert!(ledger.created(true).await.is_empty(), "told once");
            assert_eq!(ledger.knows(&id).await, works);
            ledger.fault(0);
            // Whoever comes next finds a world that was stored without anyone knowing.
            assert!(ledger.create_later(&id, size, Some(who(2))).await?);
            ledger.created(true).await;
            let owner = if kind == 201 { who(2) } else { who(1) };
            assert_eq!(ledger.owners().await, [(id.clone(), owner)], "{kind}");
        }
        // At most a few at once, and the others can be tried again.
        let ledger = Ledger::unreliable(Options::default()).await?;
        let mut begun = 0;
        for n in 0..8 {
            let id = WorldId::parse(format!("W{n}"))?;
            begun += usize::from(ledger.create_later(&id, (100, 60), None).await?);
        }
        assert_eq!(begun, MAX_BIRTHS);
        Ok(())
    }

    /// The power fails while a commit is on its way to the disk, so any of its pages may
    /// be missing. What was confirmed before is always there, and nothing is there by half.
    #[tokio::test]
    async fn a_torn_commit_gives_a_state_that_existed() -> ComfortResult<()> {
        const PAGE: usize = 4096;
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        let id = owned(&ledger).await?;
        let path = database::file(&dir.0);
        let mut states = vec![ledger.state.lock().await.economy.clone()];
        let mut files = vec![std::fs::read(&path).unwrap()];
        for (n, x) in (0..3u16).zip(5..) {
            let (_, ticket) = ledger
                .purchase_later(who(3), order(10 + u64::from(n), 1, 0, 1))
                .await?;
            place(&ledger, 1, &id, x, 4 - n).await?;
            assert!(ticket.is_some() && ledger.store_edits().await.is_empty());
            states.push(ledger.state.lock().await.economy.clone());
            files.push(std::fs::read(&path).unwrap());
        }
        drop(ledger);
        let mut seen = BTreeSet::new();
        for n in 0..3 {
            let (old, new) = (&files[n], &files[n + 1]);
            let page = |file: &[u8], i: usize| {
                let end = file.len().min((i + 1) * PAGE);
                file.get(i * PAGE..end).unwrap_or_default().to_vec()
            };
            let count = new.len().div_ceil(PAGE);
            let changed: Vec<usize> = (0..count)
                .filter(|i| page(old, *i) != page(new, *i))
                .collect();
            assert!(changed.len() > 1, "a commit changes data and the header");
            // Each page alone missing, each alone arrived, and random halves.
            let mut seed = 0x9e37_79b9_7f4a_7c15_u64 ^ n as u64;
            let mut cuts: Vec<Vec<bool>> = Vec::new();
            for k in 0..changed.len() {
                cuts.push((0..changed.len()).map(|i| i != k).collect());
                cuts.push((0..changed.len()).map(|i| i == k).collect());
            }
            for _ in 0..12 {
                cuts.push(
                    changed
                        .iter()
                        .map(|_| {
                            seed ^= seed << 13;
                            seed ^= seed >> 7;
                            seed ^= seed << 17;
                            seed & 1 == 1
                        })
                        .collect(),
                );
            }
            cuts.push(vec![true; changed.len()]);
            let mut checks = tokio::task::JoinSet::new();
            let here = tokio::task::LocalSet::new();
            for cut in cuts {
                let mut file = old.clone();
                file.resize(new.len().max(old.len()), 0);
                for (i, _) in changed.iter().zip(&cut).filter(|(_, there)| **there) {
                    let bytes = page(new, *i);
                    file[i * PAGE..i * PAGE + bytes.len()].copy_from_slice(&bytes);
                }
                let (states, id) = (states.clone(), id.clone());
                checks.spawn_local_on(
                    async move {
                        let torn = Dir::new();
                        std::fs::create_dir(torn.0.join("database")).unwrap();
                        std::fs::write(database::file(&torn.0), file).unwrap();
                        // What a start reads, without the writes that follow it.
                        let backend = database::open(&torn.0).await.map_err(|e| e.to_string());
                        let backend = backend.unwrap_or_else(|e| panic!("{e}, {n} {cut:?}"));
                        let recovered = recover(&backend, false).await.unwrap();
                        let world = read(&backend, &recovered, &id).await.unwrap().world;
                        let found = states.iter().position(|s| *s == recovered.economy);
                        let found = found.unwrap_or_else(|| panic!("unknown state, {n} {cut:?}"));
                        assert!(found == n || found == n + 1, "{n} became {found}, {cut:?}");
                        for (k, x) in (0..3).zip(5..) {
                            let there = world.tile(TilePos::new(x, 0)).unwrap().fg.0;
                            assert_eq!(there, if k < found { 2 } else { 0 });
                        }
                        found
                    },
                    &here,
                );
            }
            here.run_until(async {
                while let Some(found) = checks.join_next().await {
                    seen.insert(found.unwrap());
                }
            })
            .await;
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), [0, 1, 2, 3]);
        Ok(())
    }
}
