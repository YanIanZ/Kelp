//! Goods in storage boxes. Bag, container, gems and tile change in one entry.
use super::super::lockers::{called, places, upgrade, Act, Inside, VAULT};
use super::cases::{gone, spot, At, Spot};
use super::*;
use crate::base::TileId;

/// A change of a box, to be told once its batch is stored.
pub(in crate::listener) struct Stored {
    pub cell: TileCell,
    pub ticket: u64,
    /// For whoever did it.
    pub answer: String,
}

/// Finds a box for somebody who may open it.
fn open(state: &State, account: AccountId, id: &WorldId, at: At) -> ComfortResult<Spot> {
    let found = spot(state, account, id, at)?;
    match at.1 {
        VAULT if found.owner != account => Err(ComfortError::forbidden("only the owner opens it")),
        _ if !found.manages => Err(ComfortError::forbidden(
            "only the owner and co-owners open it",
        )),
        _ => Ok(found),
    }
}
/// Each item once, with its number.
fn goods(container: &Container) -> BTreeMap<u32, u64> {
    let mut all = BTreeMap::new();
    for stack in container.stacks() {
        *all.entry(stack.item.get() as u32).or_default() += u64::from(stack.count);
    }
    all
}
/// How much more of an item fits into a box, whose container may have more slots than it.
fn room(container: &Container, most: usize, what: ItemId) -> u64 {
    let free = most.saturating_sub(container.stacks().count()) as u64;
    let same = container.stacks().filter(|s| s.item == what);
    let gaps: u64 = same
        .map(|s| u64::from(CAPACITY.saturating_sub(s.count)))
        .sum();
    gaps + free * u64::from(CAPACITY)
}

impl Ledger {
    /// What is in a box.
    pub async fn inside(&self, account: AccountId, id: &WorldId, at: At) -> ComfortResult<Inside> {
        let guard = self.state.lock().await;
        let found = open(&guard, account, id, at)?;
        let Words::Locker(locker) = found.words else {
            return Err(gone());
        };
        let Some(container) = found.container else {
            return Ok(Inside {
                locker,
                ..Inside::default()
            });
        };
        let container = guard.economy.containers().get(container)?;
        Ok(Inside {
            locker,
            goods: goods(container).into_iter().collect(),
            used: container.stacks().count(),
        })
    }

    pub async fn store_later(
        &self,
        (account, name): (AccountId, String),
        id: &WorldId,
        at: At,
        act: Act,
    ) -> ComfortResult<Stored> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let found = open(state, account, id, at)?;
        let Words::Locker(locker) = &found.words else {
            return Err(gone());
        };
        let bag = self.open_bag(state, account)?;
        let container = match (found.container, &act) {
            (None, Act::Put(..)) => Some(self.empty_case(state)?),
            (container, _) => container,
        };
        let most = places(at.1);
        let all = state.economy.containers();
        let mut items = all.begin();
        let mut tile = found.tile;
        let mut paid = None;
        // Whoever names a number gets that, or nothing.
        let exact = matches!(act, Act::Take(..));
        // Everything that moves, and whether it goes in.
        let (put, wanted): (bool, Vec<(u32, u32)>) = match act {
            Act::Put(raw, count) => {
                if matches!(raw, 18 | 32) {
                    return Err(ComfortError::conflict("You'd be sorry if you lost that!"));
                }
                let what = item(raw.into());
                if count == 0 || !all.get(bag)?.contains(what, count) {
                    return Err(ComfortError::conflict("You don't have that many!"));
                }
                if room(all.get(container.ok_or_else(gone)?)?, most, what) < count.into() {
                    return Err(ComfortError::limit_exceeded("The box is full."));
                }
                (true, vec![(raw, count)])
            }
            Act::Take(raw, count) => {
                let (from, what) = (all.get(container.ok_or_else(gone)?)?, item(raw.into()));
                if count == 0 || !from.contains(what, count) {
                    return Err(ComfortError::conflict("There aren't that many any more."));
                }
                (false, vec![(raw, count)])
            }
            Act::Stash(keep) => {
                let (into, held) = (all.get(container.ok_or_else(gone)?)?, all.get(bag)?);
                let more = goods(into).into_keys().map(|raw| {
                    let stays = u64::from(keep.contains(&raw));
                    (
                        raw,
                        held.count(item(raw.into())).saturating_sub(stays) as u32,
                    )
                });
                (true, more.filter(|(_, count)| *count > 0).collect())
            }
            Act::Empty => {
                let from = all.get(container.ok_or_else(gone)?)?;
                let cut = |n: u64| n.min(CAPACITY.into()) as u32;
                (
                    false,
                    goods(from).into_iter().map(|(r, n)| (r, cut(n))).collect(),
                )
            }
            Act::Upgrade => {
                let (next, gems) = upgrade(at.1).ok_or_else(gone)?;
                if state.economy.balance(account, &credit()) < gems {
                    return Err(ComfortError::conflict("You don't have enough gems."));
                }
                tile.fg = TileId(crate::base::num::convert(next)?);
                let key = format!("box:{}", state.economy.receipts() + 1);
                let tx = TransactionBuilder::new(&key, "storage upgrade")?;
                paid = Some(tx.withdraw(account, &credit(), gems));
                (true, Vec::new())
            }
        };
        let mut moved = Vec::new();
        if let (Some(container), false) = (container, wanted.is_empty()) {
            if put && all.get(container)?.slots().len() < most {
                items.grow(all, container, most)?;
            }
            for (raw, count) in &wanted {
                let what = item((*raw).into());
                // One of several things that does not fit is left out, or a part of it.
                let (from, to, room) = match put {
                    true => (
                        bag,
                        container,
                        room(items.view(all, container)?, most, what),
                    ),
                    false => {
                        let held = items.view(all, bag)?;
                        let room = u64::from(CAPACITY).saturating_sub(held.count(what));
                        let fits = |n: u32| held.can_add(&self.catalog, &ItemStack::new(what, n));
                        let n = room.min((*count).into()) as u32;
                        (container, bag, if n > 0 && fits(n) { room } else { 0 })
                    }
                };
                let n = room.min((*count).into()) as u32;
                if n == 0 || (exact && n < *count) {
                    continue;
                }
                items.transfer(all, &self.catalog, from, to, what, n)?;
                moved.push((*raw, n));
            }
        }
        if moved.is_empty() && paid.is_none() {
            return Err(match (put, wanted.is_empty()) {
                (true, true) => ComfortError::conflict("You have nothing that is in here."),
                (true, false) => ComfortError::limit_exceeded("The box is full."),
                _ => ComfortError::limit_exceeded("You don't have room to pick that up!"),
            });
        }
        let what = match moved.as_slice() {
            [(raw, n)] => called(*raw, (*n).into()),
            many => {
                let n: u64 = many.iter().map(|m| u64::from(m.1)).sum();
                format!("{n} items of {} kinds", many.len())
            }
        };
        let answer = match (&paid, put) {
            (Some(_), _) => format!("It has {} places now.", places(tile.fg.0.into())),
            (None, true) => format!("You put in {what}."),
            (None, false) => format!("You take {what}."),
        };
        let next = match paid {
            Some(_) => locker.clone(),
            None => locker.after(&name, put, what, now_ms()),
        };
        let left = match container {
            Some(container) => items.view(all, container)?.stacks().next().is_some(),
            None => false,
        };
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let detail = TileDetail {
            container: container.filter(|_| left),
            ..Words::Locker(next).detail()
        };
        let mut change = world.begin(1);
        if tile != found.tile {
            change.set(world, found.p, tile)?;
        }
        change.set_detail(world, found.p, Some(detail))?;
        change.empties(found.p);
        let edit = world.stage(&change, Authority::Server)?;
        let prepared = match paid {
            Some(tx) => {
                let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
                prepared.with_world(edit.clone())
            }
            None => state.economy.prepare_terrain(items, edit.clone())?,
        };
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok(Stored {
            cell: comfort_world::cell(tile),
            ticket,
            answer,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::lockers::Locker;
    use super::super::tests::{order, who, Dir};
    use super::*;
    use crate::permissions::AccessChange;
    use crate::worlds::Policy;
    use comfort::prelude::ComfortEngine;

    const SMALL: At = ((0, 0), 6286);

    /// Dirt, rock and gems of a player.
    async fn has(ledger: &Ledger, n: u64) -> (u16, u16, i32) {
        let (bag, gems, _) = ledger.bag(who(n)).await.unwrap();
        let count = |raw| bag.iter().find(|b| b.0 == raw).map_or(0, |b| b.1);
        (count(2), count(10), gems)
    }
    /// A world of player 1 with a box, who then has 20 dirt and 30 rock.
    async fn start(ledger: &Ledger, name: &str, raw: u32) -> ComfortResult<WorldId> {
        let id = WorldId::parse(name)?;
        ledger.purchase(who(1), order(1, 21, 30, 1)).await?;
        ledger.bag(who(2)).await?;
        {
            // Gems for an upgrade, 199 in all.
            let mut state = ledger.state.lock().await;
            let tx = TransactionBuilder::new(&format!("supply:test:{name}"), "supply gems")?;
            let tx = tx.deposit(who(1), &credit(), 100);
            let prepared = state.economy.prepare(&ledger.catalog, tx, 0)?;
            ledger.absorb(&mut state, prepared)?;
        }
        let mut engine = ComfortEngine::new(Default::default())?;
        ledger.enter(engine.state_mut(), &id, Some(who(1))).await?;
        let cell = TileCell {
            fg_raw: raw,
            ..TileCell::AIR
        };
        let extra = Extra {
            words: Some(Words::Locker(Locker::default())),
            spends: Some(2),
            ..Extra::default()
        };
        let bag = vec![(2, 20), (10, 30), (18, 1), (32, 1)];
        ledger
            .change_later(who(1), &id, (0, 0), cell, &bag, extra)
            .await?;
        Ok(id)
    }
    fn by(n: u64) -> (AccountId, String) {
        (who(n), format!("P{n}"))
    }

    #[tokio::test]
    async fn goods_survive_a_crash_an_upgrade_and_strangers() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        let id = start(&ledger, "BOXES", 6286).await?;
        let act = |n, act| ledger.store_later(by(n), &id, SMALL, act);
        for bad in [
            Act::Put(2, 0),
            Act::Put(2, 21),
            Act::Put(18, 1),
            Act::Take(2, 1),
            Act::Stash(vec![]),
            Act::Empty,
        ] {
            assert!(act(1, bad.clone()).await.is_err(), "{bad:?}");
        }
        act(1, Act::Put(2, 5)).await?;
        act(1, Act::Put(10, 7)).await?;
        for stolen in [Act::Take(2, 1), Act::Empty, Act::Put(2, 1), Act::Upgrade] {
            let no = act(2, stolen).await.err().unwrap();
            assert_eq!(no.kind(), crate::base::ErrorKind::Forbidden);
        }
        assert!(ledger.inside(who(2), &id, SMALL).await.is_err());
        // One rock is worn, so to speak.
        let stash = act(1, Act::Stash(vec![10])).await?;
        assert_eq!(stash.answer, "You put in 37 items of 2 kinds.");
        assert_eq!(has(&ledger, 1).await, (0, 1, 199));
        let bigger = act(1, Act::Upgrade).await?;
        assert_eq!(bigger.cell.fg_raw, 6288);
        assert!(
            act(1, Act::Take(2, 1)).await.is_err(),
            "the old one is gone"
        );
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);

        // Recovery compares the totals of items and gems.
        let ledger = dir.open_with(Options::default()).await;
        let at = ((0, 0), 6288);
        let act = |act| ledger.store_later(by(1), &id, at, act);
        let inside = ledger.inside(who(1), &id, at).await?;
        assert_eq!((inside.goods, inside.used), (vec![(2, 20), (10, 29)], 2));
        assert_eq!(inside.locker.moves.len(), 3);
        assert_eq!(has(&ledger, 1).await, (0, 1, 99));
        assert!(act(Act::Upgrade).await.is_err(), "too few gems");
        assert!(act(Act::Take(2, 21)).await.is_err());
        let bag = vec![(10, 1), (18, 1), (32, 1)];
        // The box itself would lie on the ground.
        let extra = Extra {
            leaves: Some(Vec::new()),
            ..Extra::default()
        };
        let dig = ledger.change_later(who(1), &id, (0, 0), TileCell::AIR, &bag, extra);
        assert!(dig.await.unwrap_err().message().contains("Empty it"));
        act(Act::Take(2, 20)).await?;
        act(Act::Empty).await?;
        assert_eq!(has(&ledger, 1).await, (20, 30, 99));
        assert!(!matches!(ledger.words(&id, (0, 0)).await, Some(Words::Locker(l)) if l.full));
        assert!(ledger.store_edits().await.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn a_box_takes_as_many_stacks_as_it_has_places() -> ComfortResult<()> {
        let ledger = Ledger::unreliable(Options::default()).await?;
        let id = start(&ledger, "FULL", 6286).await?;
        let act = |act| ledger.store_later(by(1), &id, SMALL, act);
        act(Act::Put(2, 20)).await?;
        for page in 2..21 {
            ledger.purchase(who(1), order(page, 200, 0, 1)).await?;
            act(Act::Put(2, 200)).await?;
        }
        assert_eq!(ledger.inside(who(1), &id, SMALL).await?.used, 20);
        ledger.purchase(who(1), order(21, 200, 0, 1)).await?;
        assert!(act(Act::Put(10, 1)).await.is_err(), "no place is left");
        assert!(act(Act::Put(2, 181)).await.is_err());
        // What is there is filled up, and the rest stays in the bag.
        act(Act::Stash(vec![])).await?;
        let inside = ledger.inside(who(1), &id, SMALL).await?;
        assert_eq!((inside.goods, inside.used), (vec![(2, 4000)], 20));
        assert_eq!(has(&ledger, 1).await.0, 20);
        // A single kind is taken in part too, but a number is a number.
        assert!(act(Act::Take(2, 181)).await.is_err());
        act(Act::Empty).await?;
        assert_eq!(has(&ledger, 1).await.0, 200);
        assert!(act(Act::Empty).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn what_is_not_stored_never_moved_and_the_vault_is_for_one() -> ComfortResult<()> {
        let ledger = Ledger::unreliable(Options::default()).await?;
        let id = start(&ledger, "VAULT", VAULT).await?;
        let at = ((0, 0), VAULT);
        let act = |n, act| ledger.store_later(by(n), &id, at, act);
        act(1, Act::Put(2, 5)).await?;
        assert!(act(1, Act::Upgrade).await.is_err());
        // A co-owner opens other boxes, but not this one.
        let trusted = Policy::Access(AccessChange::SetLevel {
            target: who(2),
            level: Access::CoOwner,
        });
        ledger.manage(who(1), &id, trusted).await?;
        assert!(ledger
            .may(who(2), &id, WorldAction::ManageSettings, (0, 0))
            .await
            .is_ok());
        for theirs in [Act::Take(2, 1), Act::Put(2, 1), Act::Empty] {
            let no = act(2, theirs).await.err().unwrap();
            assert_eq!(no.kind(), crate::base::ErrorKind::Forbidden);
        }
        assert!(ledger.inside(who(2), &id, at).await.is_err());
        assert!(ledger.store_edits().await.is_empty());
        ledger.fault(1);
        let lost = act(1, Act::Take(2, 5)).await?;
        assert_eq!(ledger.store_edits().await, [lost.ticket]);
        ledger.fault(0);
        assert_eq!(has(&ledger, 1).await.0, 15);
        assert_eq!(ledger.inside(who(1), &id, at).await?.goods, [(2, 5)]);
        Ok(())
    }
}
