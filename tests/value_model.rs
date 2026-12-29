//! Random transactions compared with a simple independent model, plus recovery.
use kelp_server::base::*;
use kelp_server::economy::*;
use kelp_server::inventory::*;
use kelp_server::testing::{account, currencies, item, items, pearl};
use std::collections::BTreeMap;

const ROCK: u64 = 10;
const PEOPLE: u64 = 4;

/// What the balances should be, computed without any of the tested code.
#[derive(Clone, Debug, Default, PartialEq)]
struct Model {
    money: BTreeMap<u64, u64>,
    rocks: BTreeMap<u64, u64>,
    held: BTreeMap<Holder, u64>,
}
impl Model {
    fn get(map: &BTreeMap<u64, u64>, n: u64) -> u64 {
        map.get(&n).copied().unwrap_or(0)
    }
    fn matches(&self, e: &Economy, bags: &[ContainerId]) {
        for n in 1..=PEOPLE {
            assert_eq!(e.balance(account(n), &pearl()), Self::get(&self.money, n));
            let bag = e.containers().get(bags[n as usize - 1]).unwrap();
            assert_eq!(bag.count(item(ROCK)), Self::get(&self.rocks, n));
        }
        for (holder, amount) in &self.held {
            assert_eq!(e.wallets().balance(*holder, &pearl()), *amount);
        }
        let total: u64 = self.money.values().chain(self.held.values()).sum();
        assert_eq!(e.wallets().issued(&pearl()), total);
        assert_eq!(e.issued_items(item(ROCK)), self.rocks.values().sum::<u64>());
        assert!(e.wallets().reconcile().is_empty() && e.reconcile_items().is_empty());
    }
}

/// Person, change of money, change of rocks.
type Move = (u64, i64, i64);

/// A trade as signed amounts per person, which the model can check itself.
fn apply(model: &Model, moves: &[Move]) -> Option<Model> {
    let mut next = model.clone();
    for (n, money, rocks) in moves {
        for (map, change) in [(&mut next.money, money), (&mut next.rocks, rocks)] {
            let value = map.entry(*n).or_default();
            *value = value.checked_add_signed(*change)?;
        }
    }
    Some(next)
}

#[test]
fn random_transactions_agree_with_a_model_and_replay_exactly() {
    let c = items();
    std::thread::scope(|s| {
        for seed in 0..8 {
            let c = &c;
            s.spawn(move || {
                let mut rng = Seed(seed).rng();
                let mut e = Economy::new(currencies());
                let mut copy = Economy::new(currencies());
                let mut bags = Vec::new();
                for n in 1..=PEOPLE {
                    let (id, p) = e
                        .prepare_container(|id| {
                            // More room than the test ever fills.
                            Ok(Container::new(id, ContainerKind::Backpack, 200)?
                                .owned_by(account(n)))
                        })
                        .unwrap();
                    copy.replay(p.journal()).unwrap();
                    e.commit(p).unwrap();
                    bags.push(id);
                }
                let mut model = Model::default();
                let mut done: Vec<(TransactionId, Vec<Move>)> = Vec::new();
                let (mut accepted, mut refused) = (0, 0);
                for i in 0..600 {
                    let (a, b) = (1 + rng.below(PEOPLE), 1 + rng.below(PEOPLE));
                    let (cash, n) = (rng.below(120), rng.below(30) as u32);
                    let (m, r) = (cash as i64, i64::from(n));
                    let bag = |n: u64| bags[n as usize - 1];
                    let tx = TransactionBuilder::new(&format!("t{i}"), "model").unwrap();
                    let bundle = Bundle::default().money(&pearl(), cash).item(item(ROCK), n);
                    let (tx, moves) = match rng.below(6) {
                        0 | 1 => (tx.reward(account(a), bag(a), &bundle), vec![(a, m, r)]),
                        2 => (tx.charge(account(a), bag(a), &bundle), vec![(a, -m, -r)]),
                        3 | 4 => (
                            tx.pay(account(a), account(b), &pearl(), cash).move_items(
                                bag(b),
                                bag(a),
                                item(ROCK),
                                n,
                            ),
                            vec![(a, -m, r), (b, m, -r)],
                        ),
                        _ => {
                            // Refund something that happened earlier, maybe twice.
                            let Some((id, moves)) = rng.pick(&done).cloned() else {
                                continue;
                            };
                            let fresh = !e.receipt(id).is_some_and(|_| {
                                let key = IdempotencyKey::parse(format!("refund:{}", id.get()));
                                e.receipt_for(&key.unwrap()).is_some()
                            });
                            let back: Vec<_> = moves.iter().map(|(n, m, r)| (*n, -m, -r)).collect();
                            let before = e.clone();
                            match e.refund(c, id, i) {
                                Ok(_) if fresh => {
                                    model = apply(&model, &back).expect("model allows it");
                                    // Refunds have no separate prepare step.
                                    copy = e.clone();
                                }
                                Ok(_) => assert_eq!(e, before, "a second refund is a replay"),
                                Err(_) => {
                                    assert_eq!(e, before);
                                    assert!(apply(&model, &back).is_none());
                                }
                            }
                            model.matches(&e, &bags);
                            continue;
                        }
                    };
                    let valid = cash > 0
                        && n > 0
                        && (moves.len() == 1 || a != b)
                        && apply(&model, &moves).is_some();
                    let before = e.clone();
                    match e.prepare(c, tx, i) {
                        Ok(p) => {
                            assert!(valid, "accepted: {moves:?} {model:?}");
                            copy.replay(p.journal()).unwrap();
                            let receipt = e.commit(p).unwrap().unwrap();
                            model = apply(&model, &moves).unwrap();
                            done.push((receipt.id, moves));
                            accepted += 1;
                        }
                        Err(x) => {
                            assert!(!valid, "refused {moves:?}: {x}");
                            assert_eq!(e, before);
                            refused += 1;
                        }
                    }
                    assert_eq!(e, copy, "the journal reproduces every step");
                    model.matches(&e, &bags);
                }
                assert!(accepted > 150 && refused > 50, "{accepted} {refused}");
                let json = serde_json::to_vec(&e).unwrap();
                let back: Economy = serde_json::from_slice(&json).unwrap();
                assert_eq!(back.restore(currencies(), c).unwrap(), e);
            });
        }
    });
}

#[test]
fn escrows_survive_random_openings_and_settlements() {
    let c = items();
    for seed in 0..10 {
        let mut rng = Seed(seed).rng();
        let mut e = Economy::new(currencies());
        let mut model = Model::default();
        for n in 1..=PEOPLE {
            let open = TransactionBuilder::new(&format!("o{n}"), "t").unwrap();
            e.execute(&c, open.deposit(account(n), &pearl(), 500), 0)
                .unwrap();
            model.money.insert(n, 500);
        }
        let mut open: Vec<Holder> = Vec::new();
        for i in 0..200 {
            let n = 1 + rng.below(PEOPLE);
            if rng.below(2) == 0 {
                let amount = rng.below(200);
                let key = format!("e{i}");
                let result = e.open_escrow(&c, &key, account(n), &pearl(), amount, i);
                let has = Model::get(&model.money, n);
                assert_eq!(result.is_ok(), amount > 0 && amount <= has);
                if let Ok(h) = result {
                    model.money.insert(n, has - amount);
                    model.held.insert(h, amount);
                    open.push(h);
                }
            } else if !open.is_empty() {
                let h = open[rng.below(open.len() as u64) as usize];
                let held = model.held[&h];
                let result = e.close_escrow(&c, h, account(n), &pearl(), i);
                assert_eq!(result.is_ok(), held > 0, "settled only once");
                *model.money.entry(n).or_default() += held;
                model.held.insert(h, 0);
            }
            let total: u64 = model.money.values().chain(model.held.values()).sum();
            assert_eq!(total, 500 * PEOPLE);
            for (h, amount) in &model.held {
                assert_eq!(e.wallets().balance(*h, &pearl()), *amount);
            }
            assert!(e.wallets().reconcile().is_empty());
        }
    }
}

#[test]
fn tampered_records_are_refused() {
    let c = items();
    let mut e = Economy::new(currencies());
    let bag = e
        .create_container(|id| {
            Ok(Container::new(id, ContainerKind::Backpack, 4)?.owned_by(account(1)))
        })
        .unwrap();
    let gift = Bundle::default().money(&pearl(), 70).item(item(ROCK), 9);
    let tx = TransactionBuilder::new("gift", "t").unwrap();
    e.execute(&c, tx.reward(account(1), bag, &gift), 0).unwrap();
    let good = serde_json::to_value(&e).unwrap();
    type Edit = fn(&mut serde_json::Value);
    let edits: [(&str, Edit); 4] = [
        ("more items", |v| {
            *v.pointer_mut("/issued_items/10").unwrap() = 8.into()
        }),
        ("more money", |v| {
            *v.pointer_mut("/wallets/balances/0/2").unwrap() = 71.into()
        }),
        ("oversized stack", |v| {
            let text = v["containers"].to_string();
            let text = text.replace("\"count\":9", "\"count\":4000000000");
            v["containers"] = serde_json::from_str(&text).unwrap();
        }),
        ("unknown item", |v| {
            let text = v["containers"].to_string();
            let text = text.replace("\"item\":10", "\"item\":999999");
            v["containers"] = serde_json::from_str(&text).unwrap();
        }),
    ];
    let load = |v: serde_json::Value| {
        serde_json::from_value::<Economy>(v)
            .unwrap()
            .restore(currencies(), &c)
    };
    assert_eq!(load(good.clone()).unwrap(), e);
    for (what, edit) in edits {
        let mut v = good.clone();
        edit(&mut v);
        assert_ne!(v, good, "{what} did not apply");
        assert!(load(v).is_err(), "{what}");
    }
    // Journal entries must follow each other exactly.
    let pay = |key: &str| {
        let tx = TransactionBuilder::new(key, "t").unwrap();
        e.prepare(&c, tx.withdraw(account(1), &pearl(), 1), 0)
            .unwrap()
            .journal()
    };
    let (mut a, first) = (e.clone(), pay("p1"));
    a.replay(first.clone()).unwrap();
    assert!(a.replay(first).is_err(), "repeated");
    assert!(a.replay(pay("p2")).is_err(), "out of date");
}

#[test]
fn limits_hold_at_the_edges() {
    let c = items();
    let mut e = Economy::new(currencies());
    let tx = |key: &str| TransactionBuilder::new(key, "t").unwrap();
    let max = 1_000_000_000;
    e.execute(&c, tx("a").deposit(account(1), &pearl(), max), 0)
        .unwrap();
    e.execute(&c, tx("b").deposit(account(2), &pearl(), 5), 0)
        .unwrap();
    let before = e.clone();
    let mut many = tx("many");
    for _ in 0..65 {
        many = many.withdraw(account(1), &pearl(), 1);
    }
    for bad in [
        tx("c").deposit(account(1), &pearl(), 1),
        tx("d").pay(account(2), account(1), &pearl(), 1),
        tx("e").withdraw(account(1), &pearl(), max + 1),
        many,
    ] {
        assert!(e.execute(&c, bad, 0).is_err());
    }
    assert_eq!(e, before);
    // Several steps on one account add up before limits are checked.
    let through = tx("f")
        .withdraw(account(1), &pearl(), max)
        .deposit(account(1), &pearl(), max);
    e.execute(&c, through, 0).unwrap();
    assert!(Bundle::default().item(item(1), u32::MAX).times(2).is_err());
    assert!(Bundle::default()
        .money(&pearl(), u64::MAX)
        .times(2)
        .is_err());
}
