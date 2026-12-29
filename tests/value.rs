//! Conservation tests for inventory and economy.
use kelp_server::base::*;
use kelp_server::economy::*;
use kelp_server::inventory::*;
use kelp_server::items::*;
use std::collections::BTreeMap;

const ROCK: u64 = 1;
const HAT: u64 = 2;
const CAP: u64 = 3;
const BADGE: u64 = 4;

fn item(n: u64) -> ItemId {
    ItemId::new(n).unwrap()
}
fn acct(n: u64) -> AccountId {
    AccountId::new(n).unwrap()
}
fn pearls() -> CurrencyId {
    CurrencyId::parse("pearl").unwrap()
}
fn catalog() -> ItemCatalog {
    ItemCatalog::new([
        ItemBuilder::new(ROCK, "rock", "Rock")
            .solid_block(4)
            .stack(10)
            .build()
            .unwrap(),
        ItemBuilder::new(HAT, "hat", "Hat")
            .clothing(EquipSlot::Head)
            .build()
            .unwrap(),
        ItemBuilder::new(CAP, "cap", "Cap")
            .clothing(EquipSlot::Head)
            .build()
            .unwrap(),
        ItemBuilder::new(BADGE, "badge", "Badge")
            .untradable()
            .build()
            .unwrap(),
    ])
    .unwrap()
}
fn currencies() -> CurrencyRegistry {
    let mut r = CurrencyRegistry::default();
    r.register(Currency {
        id: pearls(),
        name: "Pearl".into(),
        symbol: "P".into(),
        decimals: 0,
        max_balance: 1_000_000,
        transferable: true,
    })
    .unwrap();
    r
}
/// Several commits stored as one journal entry must equal the same commits alone.
#[test]
fn a_batch_of_transactions_replays_exactly() {
    let catalog = catalog();
    let mut live = Economy::new(currencies());
    let start = live.clone();
    let mut batch = None;
    let (a, made) = live
        .prepare_container(|id| {
            Ok(Container::new(id, ContainerKind::Backpack, 4)?.owned_by(acct(1)))
        })
        .unwrap();
    live.absorb(&mut batch, made).unwrap();
    let pay = Bundle::default().money(&pearls(), 50).item(item(ROCK), 3);
    let first = TransactionBuilder::new("gift:1", "gift")
        .unwrap()
        .reward(acct(1), a, &pay);
    let first = live.prepare(&catalog, first, 1).unwrap();
    live.absorb(&mut batch, first).unwrap();
    for n in 2..5 {
        let tx = TransactionBuilder::new(&format!("buy:{n}"), "buy")
            .unwrap()
            .withdraw(acct(1), &pearls(), 10)
            .reward(acct(1), a, &Bundle::default().item(item(ROCK), 1));
        let tx = live.prepare(&catalog, tx, n).unwrap();
        live.absorb(&mut batch, tx).unwrap();
    }
    // A repeated key changes nothing and has no place in a batch.
    let again = TransactionBuilder::new("buy:4", "buy")
        .unwrap()
        .withdraw(acct(1), &pearls(), 10)
        .reward(acct(1), a, &Bundle::default().item(item(ROCK), 1));
    let again = live.prepare(&catalog, again, 9).unwrap();
    assert!(again.is_replay() && live.absorb(&mut batch, again).is_err());
    let json = serde_json::to_string(&batch.unwrap()).unwrap();
    let mut replayed = start.clone();
    replayed
        .replay(serde_json::from_str(&json).unwrap())
        .unwrap();
    assert_eq!(replayed, live);
    assert_eq!((live.revision(), live.balance(acct(1), &pearls())), (1, 20));
    // An entry that names a receipt twice is damaged.
    let mut damaged = start;
    let twice = json.replace("buy:3", "buy:2");
    assert!(damaged
        .replay(serde_json::from_str(&twice).unwrap())
        .is_err());
}

fn bag(all: &mut Containers, owner: u64, slots: usize) -> ContainerId {
    all.create(|id| Ok(Container::new(id, ContainerKind::Backpack, slots)?.owned_by(acct(owner))))
        .unwrap()
}

fn purse(e: &mut Economy, owner: u64, slots: usize) -> ContainerId {
    e.create_container(|id| {
        Ok(Container::new(id, ContainerKind::Backpack, slots)?.owned_by(acct(owner)))
    })
    .unwrap()
}

#[test]
fn slots_metadata_and_equipment() {
    let c = catalog();
    let mut all = Containers::default();
    let a = bag(&mut all, 1, 4);
    let worn = all
        .create(|id| Ok(Container::equipment(id, acct(1))))
        .unwrap();
    let mut tx = all.begin();
    tx.add(&all, &c, a, ItemStack::new(item(ROCK), 25)).unwrap();
    let counts = |tx: &InventoryTransaction, all: &Containers, id| {
        tx.view(all, id)
            .unwrap()
            .slots()
            .iter()
            .map(|s| s.as_ref().map_or(0, |s| s.count))
            .collect::<Vec<_>>()
    };
    assert_eq!(counts(&tx, &all, a), [10, 10, 5, 0]);
    // All or nothing: 16 does not fit, 15 does.
    assert!(tx.add(&all, &c, a, ItemStack::new(item(ROCK), 16)).is_err());
    assert_eq!(counts(&tx, &all, a), [10, 10, 5, 0]);
    tx.split(&all, &c, a, 0, 3, 4).unwrap();
    assert!(tx.split(&all, &c, a, 0, 3, 1).is_err());
    assert_eq!(counts(&tx, &all, a), [6, 10, 5, 4]);
    tx.merge(&all, &c, a, 3, 2).unwrap();
    tx.swap(&all, &c, a, 0, 3).unwrap();
    assert_eq!(counts(&tx, &all, a), [0, 10, 9, 6]);
    tx.sort(&all, &c, a).unwrap();
    assert_eq!(counts(&tx, &all, a), [10, 10, 5, 0]);
    assert!(
        all.get(a).unwrap().stacks().next().is_none(),
        "nothing is visible before commit"
    );
    tx.remove(&all, a, item(ROCK), 5).unwrap();
    let named = ItemMeta {
        label: Some("Lucky".into()),
        ..ItemMeta::default()
    };
    tx.add(
        &all,
        &c,
        a,
        ItemStack::new(item(HAT), 1).with_meta(named.clone()),
    )
    .unwrap();
    tx.add(&all, &c, a, ItemStack::new(item(CAP), 1)).unwrap();
    // Wearing the cap returns the hat with its metadata, although the bag is full.
    tx.equip(&all, &c, a, 2, worn).unwrap();
    tx.equip(&all, &c, a, 3, worn).unwrap();
    let hat = tx.view(&all, a).unwrap().slots()[2]
        .clone()
        .or(tx.view(&all, a).unwrap().slots()[3].clone())
        .unwrap();
    assert_eq!((hat.item, hat.meta.as_deref()), (item(HAT), Some(&named)));
    assert!(
        tx.equip(&all, &c, a, 0, worn).is_err(),
        "rocks are not wearable"
    );
    assert!(
        tx.swap(&all, &c, worn, 0, 1).is_err(),
        "caps do not go on feet"
    );
    tx.unequip(&all, &c, worn, 0, a).unwrap();
    assert_eq!(tx.net()[&item(ROCK)], 20);
    let other = {
        let mut t = all.begin();
        t.add(&all, &c, a, ItemStack::new(item(ROCK), 1)).unwrap();
        t
    };
    all.commit(tx).unwrap();
    assert!(
        all.commit(other).is_err(),
        "stale transaction must not overwrite"
    );
    let json = serde_json::to_string(&all).unwrap();
    let back: Containers = serde_json::from_str(&json).unwrap();
    back.validate(&c).unwrap();
    assert_eq!(back, all);
}

#[test]
fn reservations_binding_and_trading() {
    let c = catalog();
    let mut all = Containers::default();
    let (a, b) = (bag(&mut all, 1, 4), bag(&mut all, 2, 4));
    let mut tx = all.begin();
    tx.add(&all, &c, a, ItemStack::new(item(ROCK), 10)).unwrap();
    tx.add(&all, &c, a, ItemStack::new(item(BADGE), 1)).unwrap();
    let bound = ItemMeta {
        bound_to: Some(acct(1)),
        ..ItemMeta::default()
    };
    tx.add(
        &all,
        &c,
        a,
        ItemStack::new(item(HAT), 1).with_meta(bound.clone()),
    )
    .unwrap();
    assert!(tx
        .add(&all, &c, b, ItemStack::new(item(HAT), 1).with_meta(bound))
        .is_err());
    assert!(tx.transfer(&all, &c, a, b, item(HAT), 1).is_err());
    assert!(tx.transfer(&all, &c, a, b, item(BADGE), 1).is_err());
    let r = tx.reserve(&all, a, item(ROCK), 8).unwrap();
    assert!(tx.transfer(&all, &c, a, b, item(ROCK), 3).is_err());
    assert!(tx.move_item(&all, &c, (a, 0), b, None, 3).is_err());
    tx.move_item(&all, &c, (a, 0), a, Some(3), 10).unwrap();
    tx.transfer(&all, &c, a, b, item(ROCK), 2).unwrap();
    tx.consume(&all, a, r).unwrap();
    assert!(tx.release(&all, a, r).is_err());
    assert_eq!(
        (
            tx.view(&all, a).unwrap().count(item(ROCK)),
            tx.net()[&item(ROCK)]
        ),
        (0, 2)
    );
}

/// Random operations, valid or not, never create or lose anything unrecorded.
#[test]
fn random_operations_conserve_items() {
    let c = catalog();
    for seed in 0..40 {
        let mut rng = Seed(seed).rng();
        let mut all = Containers::default();
        let bags = [
            bag(&mut all, 1, 5),
            bag(&mut all, 2, 3),
            bag(&mut all, 1, 8),
        ];
        let mut expected: BTreeMap<ItemId, i64> = BTreeMap::new();
        let mut done = 0;
        for _ in 0..400 {
            let mut tx = all.begin();
            for _ in 0..1 + rng.below(3) {
                let (from, to) = (*rng.pick(&bags).unwrap(), *rng.pick(&bags).unwrap());
                let what = item(1 + rng.below(4));
                let n = rng.below(14) as u32;
                let (x, y) = (rng.below(9) as usize, rng.below(9) as usize);
                let ok = match rng.below(9) {
                    0 | 1 => tx.add(&all, &c, to, ItemStack::new(what, n)).is_ok(),
                    2 => tx.remove(&all, from, what, n).is_ok(),
                    3 => tx.transfer(&all, &c, from, to, what, n).is_ok(),
                    4 => tx.move_item(&all, &c, (from, x), to, Some(y), n).is_ok(),
                    5 => tx.swap(&all, &c, to, x, y).is_ok(),
                    6 => tx.split(&all, &c, to, x, y, n).is_ok(),
                    7 => tx.merge(&all, &c, to, x, y).is_ok(),
                    _ => tx.sort(&all, &c, to).is_ok(),
                };
                done += u32::from(ok);
            }
            if rng.below(4) > 0 {
                for (i, n) in tx.net() {
                    *expected.entry(*i).or_default() += n;
                }
                all.commit(tx).unwrap();
            }
            all.validate(&c).unwrap();
            for n in 1..=4 {
                let total: u64 = all.iter().map(|b| b.count(item(n))).sum();
                assert_eq!(
                    total as i64,
                    expected.get(&item(n)).copied().unwrap_or(0),
                    "seed {seed}"
                );
            }
        }
        assert!(done > 100, "operations rarely succeeded: {done}");
    }
}

#[test]
fn exchanges_are_atomic_idempotent_and_refundable() {
    let (c, p) = (catalog(), pearls());
    let mut e = Economy::new(currencies());
    let (a, b) = (acct(1), acct(2));
    let (bag_a, bag_b) = (purse(&mut e, 1, 2), purse(&mut e, 2, 2));
    let tx = |key: &str| TransactionBuilder::new(key, "test").unwrap();
    let stock = Bundle::default().item(item(ROCK), 20);
    e.execute(
        &c,
        tx("open").deposit(a, &p, 100).reward(b, bag_b, &stock),
        0,
    )
    .unwrap();
    let sale = tx("sale")
        .pay(a, b, &p, 60)
        .move_items(bag_b, bag_a, item(ROCK), 10);
    let first = e.execute(&c, sale.clone(), 1).unwrap();
    assert_eq!(e.execute(&c, sale, 2).unwrap(), first);
    assert_eq!((e.balance(a, &p), e.balance(b, &p)), (40, 60));
    assert!(
        e.execute(&c, tx("sale").pay(a, b, &p, 1), 3).is_err(),
        "same key, other content"
    );
    // The second step fails, so the first must not happen.
    let before = e.clone();
    for bad in [
        tx("x1")
            .pay(a, b, &p, 10)
            .move_items(bag_b, bag_a, item(ROCK), 11),
        tx("x2")
            .move_items(bag_b, bag_a, item(ROCK), 1)
            .pay(a, b, &p, 41),
        tx("x3").pay(a, a, &p, 1),
        tx("x4").pay(a, b, &p, 0),
        tx("x5").deposit(a, &p, 1_000_000),
        tx("x6").deposit(a, &p, u64::MAX),
        tx("x7"),
    ] {
        assert!(e.execute(&c, bad, 4).is_err());
        assert_eq!(e, before);
    }
    let stale = e.prepare(&c, tx("y").pay(a, b, &p, 1), 5).unwrap();
    e.refund(&c, first.id, 6).unwrap();
    assert!(e.commit(stale).is_err());
    let again = e.refund(&c, first.id, 7).unwrap();
    assert_eq!(again.at, 6, "second refund is a replay");
    assert!(e.refund(&c, again.id, 7).is_err());
    assert_eq!(
        (
            e.balance(a, &p),
            e.containers().get(bag_b).unwrap().count(item(ROCK))
        ),
        (100, 20)
    );
    for reserved in ["refund:9", "escrow:9:pearl"] {
        assert!(TransactionBuilder::new(reserved, "x").is_err());
    }
    // Escrow pays exactly once, and reopening by key does not take money again.
    let held = e.open_escrow(&c, "bid", a, &p, 30, 8).unwrap();
    assert_eq!(e.open_escrow(&c, "bid", a, &p, 30, 8).unwrap(), held);
    assert_eq!(e.balance(a, &p), 70);
    e.close_escrow(&c, held, b, &p, 9).unwrap();
    assert!(e.close_escrow(&c, held, a, &p, 9).is_err());
    assert_eq!((e.balance(b, &p), e.wallets().issued(&p)), (30, 100));
    assert_eq!(e.history(Holder::Account(b)).count(), 3);
    // Archiving forgets details but never permits a replay.
    e.archive(1, &ReceiptPins::none());
    assert!(e.execute(&c, tx("open").deposit(a, &p, 100), 10).is_err());
    let json = serde_json::to_string(&e).unwrap();
    let back: Economy = serde_json::from_str(&json).unwrap();
    assert_eq!(back.restore(currencies(), &c).unwrap(), e);
    let forged: Economy = serde_json::from_str(
        &json.replace("\"issued\":{\"pearl\":100}", "\"issued\":{\"pearl\":99}"),
    )
    .unwrap();
    assert!(forged.restore(currencies(), &c).is_err());
}

#[test]
fn random_payments_conserve_money_under_contention() {
    let (c, p) = (std::sync::Arc::new(catalog()), pearls());
    let mut e = Economy::new(currencies());
    for n in 1..=4 {
        let open = TransactionBuilder::new(&format!("open{n}"), "t")
            .unwrap()
            .deposit(acct(n), &p, 500);
        e.execute(&c, open, 0).unwrap();
    }
    let e = std::sync::Arc::new(std::sync::Mutex::new(e));
    std::thread::scope(|s| {
        for thread in 0..4 {
            let (e, c, p) = (e.clone(), c.clone(), p.clone());
            s.spawn(move || {
                let mut rng = Seed(thread).rng();
                for i in 0..500 {
                    let (a, b) = (acct(1 + rng.below(4)), acct(1 + rng.below(4)));
                    // Two threads share every key, so half the attempts are retries or conflicts.
                    let key = format!("{}-{i}", thread / 2);
                    let tx =
                        TransactionBuilder::new(&key, "t")
                            .unwrap()
                            .pay(a, b, &p, rng.below(200));
                    // Prepare and commit under separate locks to provoke stale commits.
                    let prepared = e.lock().unwrap().prepare(&c, tx, 0);
                    if let Ok(prepared) = prepared {
                        let _ = e.lock().unwrap().commit(prepared);
                    }
                }
            });
        }
    });
    let e = e.lock().unwrap();
    assert_eq!((1..=4).map(|n| e.balance(acct(n), &p)).sum::<u64>(), 2000);
    assert!(e.wallets().reconcile().is_empty());
    assert!(e.history(Holder::Account(acct(1))).count() > 50);
}
