//! Durable wallets, bags and worlds built on the toolkit. Selected with
//! `KELP_QA_STORAGE=toolkit`. Uses its own store and never touches the records
//! of [`super::store::Store`].
//!
//! Every change is one journal entry, so a purchase or a dug block is either
//! complete or did not happen. Worlds and the economy are folded into snapshots
//! by [`Ledger::maintain`] and [`Ledger::close`].
mod land;
mod market;
pub(super) use land::Land;

use super::{generated, shop::History, store::Bag};
use crate::base::{ComfortError, ComfortResult, CurrencyId, TilePos};
use crate::economy::{
    Bundle, Currency, CurrencyRegistry, Economy, Entry, Holder, Prepared, TransactionBuilder,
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
use tokio::sync::Mutex;

pub(super) const CAPACITY: u32 = 200;
const ALLOWANCE: u64 = 100;
const SAVE_INTERVAL_MS: u64 = 5_000;
/// Commits between snapshots of the economy.
const SNAPSHOT_EVERY: u64 = 64;
/// Entries deleted per pass, because each deletion is synced to disk.
const TRIM: usize = 16;
const MAX_WORLDS: usize = 256;
const DAILY: &str = "daily deal ";

enum Backend {
    Wal(Box<WalStorage>),
    #[cfg(feature = "postgres")]
    Postgres(comfort::adapters::postgres::PostgresStorage),
    #[cfg(test)]
    Faulty(Box<tests::Faulty>),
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

struct State {
    economy: Economy,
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
    backend: Backend,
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
        let backend = match std::env::var("KELP_PG_SOCKET") {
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
        };
        Ok(Self::start(backend, options).await?)
    }

    async fn start(backend: Backend, options: Options) -> ComfortResult<Self> {
        let ledger = Self {
            backend,
            catalog: catalog()?,
            options,
            state: Mutex::new(State {
                economy: Economy::default(),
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
        match &self.backend {
            Backend::Wal(store) => store.as_ref(),
            #[cfg(feature = "postgres")]
            Backend::Postgres(store) => store,
            #[cfg(test)]
            Backend::Faulty(store) => store.as_ref(),
        }
    }
    fn repo(&self) -> Repository<'_> {
        Repository::new(self.kv())
    }
    async fn recover(&self) -> ComfortResult<Recovered> {
        let currencies = currencies(self.options.market)?;
        self.repo().recover(currencies, &self.catalog).await
    }
    fn compact(&self) -> ComfortResult<()> {
        match &self.backend {
            Backend::Wal(store) => store.compact().map(drop),
            #[cfg(feature = "postgres")]
            Backend::Postgres(_) => Ok(()),
            #[cfg(test)]
            Backend::Faulty(_) => Ok(()),
        }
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

    /// Stores and publishes a change. If the store fails, finds out whether the
    /// change was stored anyway, because the caller must not guess.
    async fn commit(&self, state: &mut State, prepared: Prepared) -> ComfortResult<()> {
        if state.failed {
            return Err(ComfortError::storage("ledger needs a restart"));
        }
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

    /// Creates the bag and the starting allowance on first use.
    async fn bag_of(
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
                self.commit(state, prepared).await?;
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
            self.commit(state, prepared).await?;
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

    /// Same contract as [`super::store::Store::bag`].
    pub async fn bag(&self, account: AccountId) -> ComfortResult<(Bag, i32, History)> {
        let mut state = self.state.lock().await;
        self.bag_of(&mut state, account).await?;
        self.view(&state, account)
    }

    /// Repeating an order repeats its result, not the purchase.
    pub async fn purchase(&self, account: AccountId, order: Order<'_>) -> ComfortResult<Purchase> {
        let mut state = self.state.lock().await;
        let bag = self.bag_of(&mut state, account).await?;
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
                return Ok(Purchase::Claimed);
            }
        } else {
            if state.economy.balance(account, &credit()) < order.cost {
                return Ok(Purchase::Poor);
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
                return Ok(Purchase::Full);
            }
            let tx = TransactionBuilder::new(&key, &reason)?
                .withdraw(account, &credit(), order.cost)
                .reward(account, bag, &pack);
            let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
            self.commit(&mut state, prepared).await?;
        }
        let (bag, credits, history) = self.view(&state, account)?;
        Ok(Purchase::Done {
            credits,
            history,
            bag,
        })
    }

    /// Exchanges one block between a bag and a world. `after` is the bag the
    /// caller expects, so the engine's copy cannot drift from this one.
    pub async fn edit(
        &self,
        account: AccountId,
        id: &WorldId,
        (x, y): (u32, u32),
        replacement: TileCell,
        after: &Bag,
    ) -> ComfortResult<()> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        let bag = self.bag_of(state, account).await?;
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
        self.commit(state, prepared).await?;
        let live = state.worlds.get_mut(id).expect("checked above");
        live.world.apply_edit(&edit).map(drop)
    }

    /// Makes a world available to the engine, generating it on the first visit.
    /// The first visitor of a private world becomes its owner.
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
        let state = self.state.lock().await;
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
        let grid = live.world.grid();
        let dirty: u64 = grid.dirty_regions().map(|r| r.area()).sum();
        if dirty * 3 > u64::from(grid.dimensions().area()) {
            live.version = self.repo().save_world(&live.world, live.version).await?;
            live.world.mark_saved();
        } else {
            self.repo().save_world_delta(&live.world).await?;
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
        Ok(())
    }

    /// Saves changed worlds every few seconds. Cheap when nothing changed.
    pub async fn maintain(&self, now: u64) -> ComfortResult<()> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        if now < state.next_save || state.failed {
            return Ok(());
        }
        state.next_save = now + SAVE_INTERVAL_MS;
        for live in state.worlds.values_mut() {
            self.save(live).await?;
        }
        if state.economy.revision() - state.snapshot >= SNAPSHOT_EVERY {
            self.repo().snapshot_economy(&state.economy).await?;
            state.snapshot = state.economy.revision();
        }
        self.repo().trim_journal(TRIM).await.map(drop)
    }

    /// Folds everything on shutdown. Skipping it loses nothing but time.
    pub async fn close(&self) -> ComfortResult<()> {
        let mut state = self.state.lock().await;
        if state.failed {
            return Err(ComfortError::storage("ledger was not folded"));
        }
        self.fold(&mut state).await?;
        self.compact()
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
    /// succeeds first, and 100 to fail documents such as auctions instead.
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
        let fault = |n| match &ledger.backend {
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
            ledger.maintain(n * SAVE_INTERVAL_MS).await?;
        }
        let left = ledger.kv().list_keys("journal", "", 1000).await?.len();
        assert!(left <= 2 * SNAPSHOT_EVERY as usize, "{left}");
        ledger.close().await?;
        assert!(ledger.kv().list_keys("journal", "", 1000).await?.is_empty());
        Ok(())
    }
}
