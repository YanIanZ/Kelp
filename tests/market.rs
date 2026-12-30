//! Shops and auctions. All value stays accounted for.
use kelp_server::base::*;
use kelp_server::economy::*;
use kelp_server::gameplay::*;
use kelp_server::inventory::*;
use kelp_server::testing::{account, currencies, item, items, pearl};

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
