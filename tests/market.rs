//! Shops, auctions and items on the ground. All value stays accounted for.
use kelp_server::base::*;
use kelp_server::economy::*;
use kelp_server::entities::*;
use kelp_server::gameplay::*;
use kelp_server::inventory::*;
use kelp_server::testing::{self, account, currencies, item, items, pearl};

const ROCK: u64 = 10;

struct Town {
    e: Economy,
    /// Backpacks of accounts 1 to 3, then a stock container of account 1.
    bags: [ContainerId; 3],
    stock: ContainerId,
}
impl Town {
    fn new() -> Self {
        let mut e = Economy::new(currencies());
        let mut make = |kind, owner| {
            e.create_container(|id| Ok(Container::new(id, kind, 4)?.owned_by(account(owner))))
                .unwrap()
        };
        let bags = [1, 2, 3].map(|n| make(ContainerKind::Backpack, n));
        let stock = make(ContainerKind::Escrow, 1);
        let mut t = Self { e, bags, stock };
        let mut open = TransactionBuilder::new("open", "test").unwrap();
        for n in 1..=3 {
            open = open.deposit(account(n), &pearl(), 1000);
        }
        let goods = Bundle::default().item(item(ROCK), 50);
        t.run(open.reward(account(1), stock, &goods)).unwrap();
        t
    }
    fn run(&mut self, tx: TransactionBuilder) -> ComfortResult<Receipt> {
        self.e.execute(&items(), tx, 0)
    }
    fn money(&self, n: u64) -> u64 {
        self.e.balance(account(n), &pearl())
    }
    fn rocks(&self, c: ContainerId) -> u64 {
        self.e.containers().get(c).unwrap().count(item(ROCK))
    }
    fn who(&self, n: u64) -> (AccountId, ContainerId) {
        (account(n), self.bags[n as usize - 1])
    }
    fn balanced(&self) {
        assert!(self.e.wallets().reconcile().is_empty());
        assert!(self.e.reconcile_items().is_empty());
    }
}

#[test]
fn shops_sell_at_the_shown_price_only() {
    let mut t = Town::new();
    let new = |bundle, price| Offer::new(account(1), t.stock, (item(ROCK), bundle), pearl(), price);
    assert!(new(0, 5).is_err() && new(5, 0).is_err());
    let mut offer = new(5, 33).unwrap();
    assert_eq!(offer.available(&t.e), 10);
    let fee = Fee::percent(10).unwrap();
    assert!(Fee::percent(51).is_err());
    let sale = offer.buy("s1", t.who(2), 2, 1, fee).unwrap();
    let receipt = t.run(sale.clone()).unwrap();
    assert_eq!((t.money(2), t.money(1)), (934, 1060), "66 minus a fee of 6");
    assert_eq!((t.rocks(t.bags[1]), offer.available(&t.e)), (10, 8));
    assert_eq!(t.e.wallets().issued(&pearl()), 2994);
    assert_eq!(t.run(sale).unwrap(), receipt, "a retry does not buy again");
    // Refused offers change nothing.
    assert!(offer.reprice(account(2), 1).is_err());
    offer.reprice(account(1), 40).unwrap();
    assert!(offer.buy("s2", t.who(2), 1, 1, fee).is_err());
    assert!(offer.buy("s2", t.who(1), 1, 2, fee).is_err());
    assert!(offer.buy("s2", t.who(2), u32::MAX, 2, fee).is_err());
    let before = t.e.clone();
    for bundles in [0, 9, 20] {
        let tx = offer.buy("s2", t.who(2), bundles, 2, fee).unwrap();
        assert!(t.run(tx).is_err(), "{bundles}");
    }
    assert_eq!(t.e, before);
    t.balanced();
}

fn terms(t: &Town) -> AuctionTerms {
    AuctionTerms {
        seller: account(1),
        return_to: t.bags[0],
        stock: t.stock,
        item: item(ROCK),
        count: 20,
        currency: pearl(),
        minimum: 100,
        step: 10,
        ends_at: 100_000,
        fee: Fee::percent(5).unwrap(),
    }
}

#[test]
fn auctions_hold_exactly_the_leading_bid() {
    let mut t = Town::new();
    let mut a = Auction::open("a1", terms(&t), &t.e, 0).unwrap();
    let bid = |t: &mut Town, a: &mut Auction, n, amount, now| {
        let step = a.bid(&t.e, t.who(n), amount, now)?;
        let receipt = t.run(step.transaction.clone())?;
        a.confirm(step, &receipt)
    };
    assert!(bid(&mut t, &mut a, 2, 99, 1).is_err());
    assert!(bid(&mut t, &mut a, 1, 100, 1).is_err(), "own auction");
    bid(&mut t, &mut a, 2, 100, 1).unwrap();
    assert!(bid(&mut t, &mut a, 2, 200, 2).is_err(), "already leading");
    assert!(bid(&mut t, &mut a, 3, 109, 2).is_err());
    assert!(bid(&mut t, &mut a, 3, 5000, 2).is_err(), "cannot pay");
    assert_eq!(a.leader(), Some((account(2), 100)));
    bid(&mut t, &mut a, 3, 110, 3).unwrap();
    assert_eq!((t.money(2), t.money(3)), (1000, 890));
    // A late bid extends the auction. Its state survives storage.
    bid(&mut t, &mut a, 2, 120, 99_000).unwrap();
    assert_eq!(a.ends_at(), 129_000);
    let json = serde_json::to_string(&a).unwrap();
    let mut a: Auction = serde_json::from_str(&json).unwrap();
    assert!(a.settle(128_999).is_err());
    assert!(bid(&mut t, &mut a, 3, 500, 129_000).is_err());
    let step = a.settle(129_000).unwrap();
    let receipt = t.run(step.transaction.clone()).unwrap();
    let again = step.clone();
    a.confirm(step, &receipt).unwrap();
    assert!(a.is_settled() && a.confirm(again, &receipt).is_err());
    assert!(a.settle(129_001).is_err());
    assert_eq!([1, 2, 3].map(|n| t.money(n)), [1114, 880, 1000]);
    assert_eq!((t.rocks(t.bags[1]), t.rocks(t.stock)), (20, 30));
    assert_eq!(
        t.e.wallets().issued(&pearl()),
        2994,
        "nothing left in escrow"
    );
    t.balanced();
}

#[test]
fn auctions_without_bids_return_the_goods() {
    let mut t = Town::new();
    let mut wrong = terms(&t);
    wrong.count = 51;
    assert!(Auction::open("x", wrong, &t.e, 0).is_err());
    assert!(Auction::open("x", terms(&t), &t.e, 100_000).is_err());
    let mut a = Auction::open("a2", terms(&t), &t.e, 0).unwrap();
    let step = a.settle(100_000).unwrap();
    let other = a.bid(&t.e, t.who(2), 100, 5).unwrap();
    let receipt = t.run(step.transaction.clone()).unwrap();
    assert!(
        a.confirm(other, &receipt).is_err(),
        "receipt of another step"
    );
    a.confirm(step, &receipt).unwrap();
    assert_eq!((t.rocks(t.bags[0]), t.rocks(t.stock)), (20, 30));
    t.balanced();
}

#[test]
fn late_bids_cannot_extend_forever() {
    let mut t = Town::new();
    let mut a = Auction::open("a3", terms(&t), &t.e, 0).unwrap();
    let mut n = 0;
    while n < 100 {
        let now = a.ends_at() - 1;
        let step = a.bid(&t.e, t.who(2 + n % 2), a.next_bid(), now);
        let Ok(step) = step else { break };
        let Ok(receipt) = t.run(step.transaction.clone()) else {
            break;
        };
        a.confirm(step, &receipt).unwrap();
        n += 1;
    }
    assert!(n > 20 && a.ends_at() <= 700_000, "{n} {}", a.ends_at());
    t.balanced();
}

fn ground(t: &mut Town, rules: GroundRules) -> GroundItems {
    let id =
        t.e.create_container(|id| Container::new(id, ContainerKind::World, 3))
            .unwrap();
    GroundItems::new(id, rules).unwrap()
}
fn commit(t: &mut Town, g: &mut GroundItems, m: GroundMove) {
    let prepared = t.e.prepare_items(m.items).unwrap();
    t.e.commit(prepared).unwrap();
    g.apply(m.change);
}

#[test]
fn drops_merge_expire_and_respect_reach() {
    let mut t = Town::new();
    let c = testing::items();
    let mut g = ground(&mut t, GroundRules::default());
    let give = Bundle::default().item(item(ROCK), 40);
    t.run(
        TransactionBuilder::new("g", "t")
            .unwrap()
            .reward(account(1), t.bags[0], &give),
    )
    .unwrap();
    let here = Vec2::new(5.0, 5.0);
    let drop = |t: &Town, g: &GroundItems, n, at, now| {
        let (who, bag) = t.who(1);
        g.drop_item(&t.e, &c, (who, bag, 0), n, at, now)
    };
    let m = drop(&t, &g, 10, here, 0).unwrap();
    commit(&mut t, &mut g, m);
    let m = drop(&t, &g, 5, Vec2::new(5.5, 5.0), 1000).unwrap();
    commit(&mut t, &mut g, m);
    assert_eq!(g.iter().count(), 1, "close drops join");
    let m = drop(&t, &g, 5, Vec2::new(9.0, 5.0), 2000).unwrap();
    commit(&mut t, &mut g, m);
    assert_eq!(g.iter().count(), 2);
    assert!(drop(&t, &g, 1, Vec2::new(f32::NAN, 0.0), 0).is_err());
    let theft = g.drop_item(&t.e, &c, (account(2), t.bags[0], 0), 1, here, 0);
    assert!(theft.is_err());

    let two = t.who(2);
    assert_eq!(g.within_reach(two.0, Vec2::new(5.0, 6.0), 0), [0]);
    let take = |t: &Town, g: &GroundItems, slot, from| g.pick_up(&t.e, &c, two, slot, from, 3000);
    assert!(take(&t, &g, 0, Vec2::new(7.0, 5.0)).is_err(), "too far");
    assert!(take(&t, &g, 0, Vec2::new(f32::NAN, 5.0)).is_err());
    assert!(take(&t, &g, 7, here).is_err());
    let m = take(&t, &g, 0, here).unwrap();
    let twice = take(&t, &g, 0, here).unwrap();
    commit(&mut t, &mut g, m);
    assert!(t.e.prepare_items(twice.items).is_err(), "taken only once");
    assert_eq!((t.rocks(t.bags[1]), g.iter().count()), (15, 1));

    // Expiry destroys exactly the old stack, although an equal newer one exists
    // in a later slot.
    let m = drop(&t, &g, 7, Vec2::new(20.0, 5.0), 500_000).unwrap();
    assert_eq!(m.change, GroundChange::Placed(0, g_item(20.0, 1_100_000)));
    commit(&mut t, &mut g, m);
    assert_eq!(g.expired(602_000), [1]);
    let gone =
        t.e.prepare_disposal("expire-1", "expired", g.container(), &[1], 602_000)
            .unwrap();
    t.e.commit(gone).unwrap();
    g.apply(GroundChange::Taken(1));
    assert_eq!((t.rocks(g.container()), g.iter().count()), (7, 1));
    assert_eq!(t.e.issued_items(item(ROCK)), 85);
    assert!(t
        .e
        .prepare_disposal("expire-1", "x", g.container(), &[0], 0)
        .is_err());
    assert!(t
        .e
        .prepare_disposal("expire-2", "x", g.container(), &[1], 0)
        .is_err());
    t.balanced();
}
fn g_item(x: f32, expires_at: u64) -> GroundItem {
    GroundItem {
        at: Vec2::new(x, 5.0),
        reserved_for: None,
        private_until: 500_000,
        expires_at,
    }
}

#[test]
fn full_bags_take_a_part_and_private_drops_wait() {
    let mut t = Town::new();
    let c = testing::items();
    let rules = GroundRules {
        private_ms: 1000,
        ..GroundRules::default()
    };
    let mut g = ground(&mut t, rules);
    let at = Vec2::new(1.0, 1.0);
    let max = u32::from(c.get(item(ROCK)).unwrap().max_stack);
    let fill = Bundle::default().item(item(ROCK), max);
    for (i, bag) in [t.bags[0], t.bags[1], t.bags[1], t.bags[1], t.bags[1]]
        .into_iter()
        .enumerate()
    {
        let tx = TransactionBuilder::new(&format!("f{i}"), "t").unwrap();
        t.run(tx.reward(account(1), bag, &fill)).unwrap();
    }
    let leave = TransactionBuilder::new("room", "t").unwrap().charge(
        account(2),
        t.bags[1],
        &Bundle::default().item(item(ROCK), 3),
    );
    t.run(leave).unwrap();
    let one = t.who(1);
    let m = g
        .drop_item(&t.e, &c, (one.0, one.1, 0), max, at, 0)
        .unwrap();
    commit(&mut t, &mut g, m);
    let pick = |t: &Town, g: &GroundItems, now| g.pick_up(&t.e, &c, t.who(2), 0, at, now);
    assert!(pick(&t, &g, 999).is_err(), "still private");
    assert!(g.within_reach(account(2), at, 999).is_empty());
    assert_eq!(g.within_reach(account(1), at, 999), [0]);
    let m = pick(&t, &g, 1000).unwrap();
    assert_eq!(m.change, GroundChange::Reduced(0));
    commit(&mut t, &mut g, m);
    assert_eq!(t.rocks(g.container()), u64::from(max) - 3);
    assert!(pick(&t, &g, 1001).is_err(), "bag is full");
    // After a crash items without a known position are placed, others dropped.
    let mut lost = GroundItems::new(g.container(), rules).unwrap();
    lost.apply(GroundChange::Placed(2, g_item(3.0, 9)));
    assert_eq!(lost.reconcile(&t.e, at, 5000).unwrap(), 2);
    assert_eq!(lost.iter().map(|(s, _)| s).collect::<Vec<_>>(), [0]);
    assert_eq!(g.reconcile(&t.e, at, 5000).unwrap(), 0);
    t.balanced();
}
