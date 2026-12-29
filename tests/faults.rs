//! Storage that fails at every single operation, before or after taking effect.
use bytes::Bytes;
use comfort::prelude::*;
use kelp_server::base::{ContainerId, Dimensions, TileId, TilePos};
use kelp_server::economy::*;
use kelp_server::gameplay::{Auction, AuctionTerms, Fee};
use kelp_server::inventory::*;
use kelp_server::permissions::{Grant, PermissionData, Permissions, RoleBuilder};
use kelp_server::storage::*;
use kelp_server::testing::{account, currencies, item, items, pearl};
use kelp_server::worlds::{Authority, Tile, World};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

type Reply<'a, T> = Pin<Box<dyn Future<Output = ComfortResult<T>> + Send + 'a>>;

/// Fails the write after `left` more writes, and all following ones, as a lost
/// connection would. `late` applies the first failing write before failing.
struct Flaky {
    inner: WalStorage,
    left: AtomicU32,
    late: bool,
}
impl Flaky {
    fn new(writes: u32, late: bool) -> Self {
        Self {
            inner: WalStorage::in_memory(),
            left: AtomicU32::new(writes),
            late,
        }
    }
    /// (apply, report success)
    fn next(&self) -> (bool, bool) {
        match self.left.load(Relaxed) {
            0 => (false, false),
            1 => {
                self.left.store(0, Relaxed);
                (self.late, false)
            }
            n => {
                self.left.store(n - 1, Relaxed);
                (true, true)
            }
        }
    }
    fn repair(&self) {
        self.left.store(u32::MAX, Relaxed);
    }
}
fn lost() -> ComfortError {
    ComfortError::storage("connection lost")
}
impl KeyValueStore for Flaky {
    fn get<'a>(&'a self, ns: &'a str, key: &'a str) -> Reply<'a, Option<(Bytes, VersionToken)>> {
        self.inner.get(ns, key)
    }
    fn put_cas<'a>(
        &'a self,
        actor: StorageActor,
        ns: &'a str,
        key: &'a str,
        value: Bytes,
        expected: Option<VersionToken>,
    ) -> Reply<'a, VersionToken> {
        Box::pin(async move {
            let (apply, ok) = self.next();
            if !apply {
                return Err(lost());
            }
            let version = self.inner.put_cas(actor, ns, key, value, expected).await?;
            ok.then_some(version).ok_or_else(lost)
        })
    }
    fn delete<'a>(&'a self, actor: StorageActor, ns: &'a str, key: &'a str) -> Reply<'a, bool> {
        Box::pin(async move {
            let (apply, ok) = self.next();
            if !apply {
                return Err(lost());
            }
            let existed = self.inner.delete(actor, ns, key).await?;
            ok.then_some(existed).ok_or_else(lost)
        })
    }
    fn list_keys<'a>(
        &'a self,
        ns: &'a str,
        prefix: &'a str,
        limit: usize,
    ) -> Reply<'a, Vec<String>> {
        self.inner.list_keys(ns, prefix, limit)
    }
}

const STEPS: u64 = 9;
const WIDTH: u64 = 16;
fn id() -> WorldId {
    WorldId::parse("FAULTS").unwrap()
}
fn fresh() -> World {
    let mut w = World::new(id(), Dimensions::new(32, 32).unwrap());
    let mut tx = w.begin(100);
    for x in 0..WIDTH as i32 {
        tx.set(&w, TilePos::new(x, 5), Tile::solid(TileId(2)))
            .unwrap();
    }
    w.commit(tx, Authority::Server).unwrap();
    w
}

/// Loads whatever is stored and continues from there until done. Each step is
/// repeatable by its key or by looking at the state, as a server would do it.
async fn work(repo: &Repository<'_>) -> ComfortResult<()> {
    let catalog = items();
    let recovered = repo.recover(currencies(), &catalog).await?;
    let (mut w, mut version) = match repo.load_world(&id()).await? {
        Some((mut w, v)) => {
            recovered.replay(&mut w)?;
            (w, v)
        }
        None => {
            assert!(recovered.edits.is_empty(), "edits of a world never stored");
            let w = fresh();
            let v = repo.save_world(&w, Version::NEW).await?;
            (w, v)
        }
    };
    let mut e = recovered.economy;
    let mine = |e: &Economy| {
        e.containers()
            .owned_by(account(1))
            .next()
            .map(Container::id)
    };
    let bag: ContainerId = match mine(&e) {
        Some(bag) => bag,
        None => {
            let (bag, p) = e.prepare_container(|id| {
                Ok(Container::new(id, ContainerKind::Backpack, 8)?.owned_by(account(1)))
            })?;
            repo.commit(&mut e, p).await?;
            bag
        }
    };
    for i in 0..STEPS {
        // Pay for a dig, then dig: one commit for value, one for terrain.
        let tx = TransactionBuilder::new(&format!("wage{i}"), "wage")?;
        let p = e.prepare(&catalog, tx.deposit(account(1), &pearl(), 10), i)?;
        repo.commit(&mut e, p).await?;
        let at = TilePos::new(i as i32, 5);
        if !w.tile(at).unwrap().is_open() {
            let mut bagged = e.containers().begin();
            bagged.add(e.containers(), &catalog, bag, ItemStack::new(item(2), 1))?;
            let mut dig = w.begin(1);
            dig.set(&w, at, Tile::AIR)?;
            let edit = w.stage(&dig, Authority::Server)?;
            let p = e.prepare_terrain(bagged, edit.clone())?;
            repo.commit(&mut e, p).await?;
            w.apply_edit(&edit)?;
        }
        match i % 4 {
            1 => repo.save_world_delta(&w).await?,
            3 => {
                version = repo.save_world(&w, version).await?;
                w.mark_saved();
                repo.checkpoint(&e).await?;
            }
            _ => {}
        }
    }
    repo.save_world(&w, version).await?;
    repo.checkpoint(&e).await
}

async fn audit(repo: &Repository<'_>) -> (Economy, Option<World>) {
    let recovered = repo.recover(currencies(), &items()).await.unwrap();
    let world = repo.load_world(&id()).await.unwrap().map(|(mut w, _)| {
        recovered.replay(&mut w).unwrap();
        w
    });
    let e = recovered.economy;
    let left = world.as_ref().map_or(WIDTH, |w| {
        w.grid().tiles().iter().filter(|t| t.fg.0 == 2).count() as u64
    });
    assert_eq!(
        left + e.issued_items(item(2)),
        WIDTH,
        "soil lost or doubled"
    );
    let paid = e.balance(account(1), &pearl());
    assert!(paid.is_multiple_of(10) && paid <= STEPS * 10, "{paid}");
    (e, world)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_write_may_fail_and_work_still_finishes_once() {
    // Count the writes of an undisturbed run first.
    let store = Flaky::new(u32::MAX, false);
    work(&Repository::new(&store)).await.unwrap();
    let writes = u32::MAX - store.left.load(Relaxed);
    let (reference, world) = audit(&Repository::new(&store)).await;
    assert!(writes > 40, "{writes}");
    let mut tasks = Vec::new();
    for n in 1..=writes {
        for late in [false, true] {
            let world = world.clone();
            let expected = reference.balance(account(1), &pearl());
            tasks.push(tokio::spawn(async move {
                let store = Flaky::new(n, late);
                let repo = Repository::new(&store);
                // Failing to delete an unreachable part may be ignored.
                let _ = work(&repo).await;
                // The failure leaves a state that is consistent by itself.
                store.repair();
                let (_, half) = audit(&repo).await;
                assert!(half.is_some() || n <= 2, "write {n}");
                work(&repo)
                    .await
                    .unwrap_or_else(|e| panic!("write {n} late {late}: {e}"));
                let (e, w) = audit(&repo).await;
                assert_eq!(e.balance(account(1), &pearl()), expected);
                assert_eq!(e.issued_items(item(2)), STEPS);
                assert_eq!(w.unwrap().grid(), world.unwrap().grid());
            }));
        }
    }
    for task in tasks {
        task.await.unwrap();
    }
}

#[tokio::test]
async fn damaged_and_missing_parts_are_reported_not_loaded() {
    let store = WalStorage::in_memory();
    let repo = Repository::new(&store);
    let version = repo.save_world(&fresh(), Version::NEW).await.unwrap();
    let part = store
        .list_keys("world", "FAULTS#", 10)
        .await
        .unwrap()
        .remove(0);
    let (good, _) = store.get("world", &part).await.unwrap().unwrap();
    let put =
        |bytes: Vec<u8>| store.put_cas(StorageActor::System, "world", &part, bytes.into(), None);
    // One flipped bit anywhere, sampled across the value.
    for at in (0..good.len()).step_by(good.len() / 40 + 1) {
        let mut bad = good.to_vec();
        bad[at] ^= 4;
        put(bad).await.unwrap();
        assert!(repo.load_world(&id()).await.is_err(), "byte {at}");
    }
    put(good[..good.len() - 1].to_vec()).await.unwrap();
    assert!(repo.load_world(&id()).await.is_err());
    put(good.to_vec()).await.unwrap();
    assert_eq!(repo.load_world(&id()).await.unwrap().unwrap().1, version);
    store
        .delete(StorageActor::System, "world", &part)
        .await
        .unwrap();
    assert!(repo.load_world(&id()).await.is_err());
}

#[tokio::test]
async fn permissions_are_stored_and_verified() {
    let store = WalStorage::in_memory();
    let repo = Repository::new(&store);
    assert!(repo.load_permissions().await.unwrap().is_none());
    let mut p = Permissions::default();
    let role = RoleBuilder::new("helper")
        .allow("chat.*")
        .define(&mut p)
        .unwrap();
    p.assign_role(None, account(1), &role, Some(50), 0).unwrap();
    p.grant(None, account(2), Grant::deny("chat.global").unwrap(), 0)
        .unwrap();
    let v = repo.save_permissions(&p, Version::NEW).await.unwrap();
    assert!(repo.save_permissions(&p, Version::NEW).await.is_err());
    let (back, loaded) = repo.load_permissions().await.unwrap().unwrap();
    assert_eq!((back.data(), loaded), (p.data(), v));
    // A role that vanished must not silently turn into no rights at all.
    let text = serde_json::to_string(p.data()).unwrap();
    let broken: PermissionData = serde_json::from_str(&text.replacen(
        "\"helper\":{\"inherits\"",
        "\"other\":{\"inherits\"",
        1,
    ))
    .unwrap();
    assert_ne!(&broken, p.data());
    assert!(Permissions::restore(broken).is_err());
}

const BIDS: [(u64, u64); 4] = [(2, 100), (3, 110), (2, 150), (3, 400)];
const END: u64 = 100_000;

/// Three players with money, goods in stock and one running auction.
async fn open_auction(repo: &Repository<'_>) {
    let mut e = Economy::new(currencies());
    let mut bags = Vec::new();
    for (n, kind) in [
        (1, ContainerKind::Backpack),
        (2, ContainerKind::Backpack),
        (3, ContainerKind::Backpack),
        (1, ContainerKind::Escrow),
    ] {
        let (bag, p) = e
            .prepare_container(|id| Ok(Container::new(id, kind, 4)?.owned_by(account(n))))
            .unwrap();
        repo.commit(&mut e, p).await.unwrap();
        bags.push(bag);
    }
    let goods = Bundle::default().item(item(10), 20);
    let mut tx = TransactionBuilder::new("open", "test").unwrap();
    for n in 1..=3 {
        tx = tx.deposit(account(n), &pearl(), 1000);
    }
    let tx = tx.reward(account(1), bags[3], &goods);
    let p = e.prepare(&items(), tx, 0).unwrap();
    repo.commit(&mut e, p).await.unwrap();
    let terms = AuctionTerms {
        seller: account(1),
        return_to: bags[0],
        stock: bags[3],
        item: item(10),
        count: 20,
        currency: pearl(),
        minimum: 100,
        step: 10,
        ends_at: END,
        fee: Fee::percent(5).unwrap(),
    };
    let auction = Auction::open("a", terms, &e, 0).unwrap();
    repo.create_auction(auction.clone()).await.unwrap();
    assert!(repo.create_auction(auction).await.is_err(), "ID is taken");
}

async fn load_auction(repo: &Repository<'_>) -> (Economy, StoredAuction) {
    let e = repo.recover(currencies(), &items()).await.unwrap().economy;
    let mut auctions = repo.load_auctions(&e).await.unwrap();
    assert_eq!(auctions.len(), 1);
    // Money that belongs to no player must be exactly the leading bid.
    let owned: u64 = (1..=3).map(|n| e.balance(account(n), &pearl())).sum();
    let held = match auctions[0].is_settled() {
        true => 0,
        false => auctions[0].leader().map_or(0, |(_, amount)| amount),
    };
    assert_eq!(e.wallets().issued(&pearl()) - owned, held, "stranded bid");
    (e, auctions.remove(0))
}

/// Places the bids that are still missing, then settles.
async fn run_auction(repo: &Repository<'_>) -> ComfortResult<()> {
    let (mut e, mut a) = load_auction(repo).await;
    let c = items();
    for (now, (n, amount)) in BIDS.into_iter().enumerate() {
        if a.is_settled() || amount < a.next_bid() {
            continue;
        }
        let who = account(n);
        let bag = e.containers().owned_by(who).next().unwrap().id();
        let step = a.bid(&e, (who, bag), amount, now as u64)?;
        if let Err(error) = repo.commit_auction(&mut e, &c, &mut a, step, 0).await {
            let next = a.bid(&e, (who, bag), 900, 50);
            assert!(next.is_err(), "continued after an unknown result");
            return Err(error);
        }
    }
    if !a.is_settled() {
        let step = a.settle(END)?;
        repo.commit_auction(&mut e, &c, &mut a, step, END).await?;
    }
    repo.checkpoint(&e).await
}

#[tokio::test]
async fn auctions_survive_a_failure_at_every_write() {
    let mut n = 1;
    loop {
        let mut undisturbed = false;
        for late in [false, true] {
            let store = Flaky::new(u32::MAX, late);
            let repo = Repository::new(&store);
            open_auction(&repo).await;
            store.left.store(n, Relaxed);
            undisturbed = run_auction(&repo).await.is_ok() && store.left.load(Relaxed) > 0;
            store.repair();
            run_auction(&repo)
                .await
                .unwrap_or_else(|e| panic!("write {n} late {late}: {e}"));
            let (e, a) = load_auction(&repo).await;
            assert!(a.is_settled());
            assert_eq!(a.leader(), Some((account(3), 400)));
            let money = [1, 2, 3].map(|n| e.balance(account(n), &pearl()));
            assert_eq!(money, [1380, 1000, 600], "write {n} late {late}");
            let won = e.containers().owned_by(account(3)).next().unwrap();
            assert_eq!(won.count(item(10)), 20);
        }
        if undisturbed {
            break;
        }
        n += 1;
    }
    assert!(n > 15, "{n}");
}

#[tokio::test]
async fn refused_and_archived_steps_are_not_guessed() {
    let store = WalStorage::in_memory();
    let repo = Repository::new(&store);
    open_auction(&repo).await;
    let (mut e, mut a) = load_auction(&repo).await;
    let c = items();
    let who = |e: &Economy, n| {
        let bag = e.containers().owned_by(account(n)).next().unwrap().id();
        (account(n), bag)
    };
    // Not affordable: nothing is stored and the auction goes on.
    let step = a.bid(&e, who(&e, 2), 5000, 1).unwrap();
    let before = a.clone();
    assert!(repo
        .commit_auction(&mut e, &c, &mut a, step, 1)
        .await
        .is_err());
    assert_eq!(a, before);
    let step = a.bid(&e, who(&e, 2), 100, 1).unwrap();
    let stale = a.bid(&e, who(&e, 3), 100, 1).unwrap();
    repo.commit_auction(&mut e, &c, &mut a, step, 1)
        .await
        .unwrap();
    assert!(repo
        .commit_auction(&mut e, &c, &mut a, stale, 1)
        .await
        .is_err());
    assert_eq!(a.leader(), Some((account(2), 100)));
    assert!(repo.delete_auction(&a).await.is_err(), "still running");
    // The stored record still relies on this receipt.
    let mut archived = e.clone();
    archived.archive(0, &ReceiptPins::none());
    assert!(repo.load_auctions(&archived).await.is_err());
    let step = a.settle(END).unwrap();
    repo.commit_auction(&mut e, &c, &mut a, step, END)
        .await
        .unwrap();
    repo.delete_auction(&a).await.unwrap();
    assert!(repo.load_auctions(&e).await.unwrap().is_empty());
    let left = store.list_keys("kelp-auction", "", 10).await.unwrap();
    assert!(left.is_empty(), "{left:?}");
}

/// Everything about value that must not change when receipts are moved away.
fn worth(e: &Economy) -> (Vec<u64>, u64, u64) {
    let money = (1..=3).map(|n| e.balance(account(n), &pearl())).collect();
    (
        money,
        e.wallets().issued(&pearl()),
        e.issued_items(item(10)),
    )
}

#[tokio::test]
async fn archiving_keeps_receipts_that_running_auctions_need() {
    let c = items();
    let mut n = 1;
    loop {
        let mut undisturbed = false;
        for late in [false, true] {
            let store = Flaky::new(u32::MAX, late);
            let repo = Repository::new(&store);
            open_auction(&repo).await;
            let (mut e, mut a) = load_auction(&repo).await;
            for (n, amount) in [(2, 100), (3, 110)] {
                let bag = e.containers().owned_by(account(n)).next().unwrap().id();
                let step = a.bid(&e, (account(n), bag), amount, 1).unwrap();
                repo.commit_auction(&mut e, &c, &mut a, step, 1)
                    .await
                    .unwrap();
            }
            let before = worth(&e);
            store.left.store(n, Relaxed);
            undisturbed =
                repo.archive_receipts(&mut e, 0).await.is_ok() && store.left.load(Relaxed) > 0;
            store.repair();
            // Whatever was written, the auction is intact after a restart.
            let (mut e, mut a) = load_auction(&repo).await;
            assert_eq!(worth(&e), before, "write {n} late {late}");
            repo.archive_receipts(&mut e, 0).await.unwrap();
            assert_eq!(repo.archive_receipts(&mut e, 0).await.unwrap(), 0);
            let archive = repo.load_archive().await.unwrap();
            assert_eq!(archive.len(), 1, "only the deposit is old");
            let (_, again) = load_auction(&repo).await;
            assert_eq!(again.leader(), Some((account(3), 110)));
            // A used key stays used, although its receipt is elsewhere.
            assert!(e.is_used(&archive[0].key));
            let twice = TransactionBuilder::new("open", "test").unwrap();
            let twice = twice.deposit(account(1), &pearl(), 1);
            assert!(e.prepare(&c, twice, 0).is_err());
            // Once its record is gone too, so can its receipts. Not earlier, because
            // the record still names a step that only the receipt proves.
            let step = a.settle(END).unwrap();
            repo.commit_auction(&mut e, &c, &mut a, step, END)
                .await
                .unwrap();
            assert_eq!(repo.archive_receipts(&mut e, 0).await.unwrap(), 0);
            assert!(repo.load_auctions(&e).await.unwrap()[0].is_settled());
            repo.delete_auction(&a).await.unwrap();
            assert_eq!(repo.archive_receipts(&mut e, 0).await.unwrap(), 3);
            let e = repo.recover(currencies(), &c).await.unwrap().economy;
            assert_eq!(worth(&e).0, [1105, 1000, 890]);
        }
        if undisturbed {
            break;
        }
        n += 1;
    }
    assert!(n > 4, "{n}");
}

#[tokio::test]
async fn cancelled_auctions_return_goods_and_refund_once() {
    let c = items();
    for bids in [0, 1] {
        for (writes, late) in (1..12).flat_map(|n| [(n, false), (n, true)]) {
            let store = Flaky::new(u32::MAX, late);
            let repo = Repository::new(&store);
            open_auction(&repo).await;
            let (mut e, mut a) = load_auction(&repo).await;
            let home = a.terms().return_to;
            if bids == 1 {
                let bag = e.containers().owned_by(account(2)).next().unwrap().id();
                let step = a.bid(&e, (account(2), bag), 100, 1).unwrap();
                repo.commit_auction(&mut e, &c, &mut a, step, 1)
                    .await
                    .unwrap();
                assert!(a.cancel(account(1), home).is_err(), "somebody has bid");
            }
            assert!(a.cancel(account(2), home).is_err());
            let step = match bids {
                0 => a.cancel(account(1), home).unwrap(),
                _ => a.void(home).unwrap(),
            };
            store.left.store(writes, Relaxed);
            let _ = repo.commit_auction(&mut e, &c, &mut a, step, 2).await;
            store.repair();
            let (mut e, mut a) = load_auction(&repo).await;
            if !a.is_settled() {
                let step = a.void(home).unwrap();
                repo.commit_auction(&mut e, &c, &mut a, step, 3)
                    .await
                    .unwrap();
            }
            assert!(a.is_cancelled() && a.void(home).is_err() && a.settle(END).is_err());
            assert_eq!(worth(&e).0, [1000; 3]);
            assert_eq!(e.containers().get(home).unwrap().count(item(10)), 20);
        }
    }
}
