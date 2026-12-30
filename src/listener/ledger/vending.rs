//! What happens with vending machines. Goods, gems and what the tile says change in one entry.
use super::super::blocks;
use super::super::vending::{Act, Offer, Vend, DIGIVEND, UPGRADE, VENDING};
use super::cases::{gone, spot, At};
use super::*;
use crate::base::TileId;

/// A change of a machine, to be told once its batch is stored.
pub(in crate::listener) struct Vended {
    pub cell: TileCell,
    pub ticket: u64,
    pub vend: Vend,
    /// For whoever did it.
    pub answer: String,
    /// The owner of the world, after a sale.
    pub owner: Option<(AccountId, String)>,
}

/// A machine that everyone can find.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::listener) struct Found {
    pub world: WorldId,
    pub offer: Offer,
    pub stock: u32,
}
/// Most machines in an answer.
const MOST_FOUND: usize = 60;

fn called(raw: u32, count: u32) -> String {
    format!("{count} {}", blocks::name(raw).unwrap_or("item".into()))
}

impl Ledger {
    pub async fn vend_later(
        &self,
        account: AccountId,
        id: &WorldId,
        at: At,
        act: Act,
    ) -> ComfortResult<Vended> {
        // Gems go from one player to another.
        self.market()?;
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let found = spot(state, account, id, at)?;
        let Words::Vend(vend) = &found.words else {
            return Err(gone());
        };
        if !found.manages && !matches!(act, Act::Buy(..)) {
            return Err(ComfortError::forbidden("only the owner changes a machine"));
        }
        let bag = self.open_bag(state, account)?;
        let container = match (found.container, &act) {
            (Some(container), _) => Some(container),
            (None, Act::Stock(..)) => Some(self.empty_case(state)?),
            _ => None,
        };
        let key = format!("vend:{}", state.economy.receipts() + 1);
        let tx = |reason: &str| TransactionBuilder::new(&key, reason);
        let mut tile = found.tile;
        let mut owner = None;
        let mut paid = None;
        let mut items = state.economy.containers().begin();
        let all = state.economy.containers();
        let held = all.get(bag)?;
        let (next, answer) = match act {
            Act::Stock(raw, count) => {
                let what = market::sellable(&self.catalog, raw.into())?;
                if matches!(raw, 18 | 32) {
                    return Err(ComfortError::conflict("You'd be sorry if you lost that!"));
                }
                let next = vend.stocked(raw, count)?;
                if !held.contains(what, count) {
                    return Err(ComfortError::conflict("You don't have that many."));
                }
                let into = container.ok_or_else(gone)?;
                items.transfer(all, &self.catalog, bag, into, what, count)?;
                (next, format!("You put in {}.", called(raw, count)))
            }
            Act::Empty => {
                let raw = vend.offer.raw;
                let from = container.ok_or_else(gone)?;
                let what = item(raw.into());
                let room = u64::from(CAPACITY).saturating_sub(held.count(what));
                let count = vend.stock.min(room as u32);
                if count == 0 || !held.can_add(&self.catalog, &ItemStack::new(what, count)) {
                    return Err(ComfortError::limit_exceeded(
                        "You don't have room to pick that up!",
                    ));
                }
                items.transfer(all, &self.catalog, from, bag, what, count)?;
                let next = Vend {
                    stock: vend.stock - count,
                    ..vend.clone()
                };
                (next, format!("You take {}.", called(raw, count)))
            }
            Act::Price(offer) => {
                let answer = match offer.price {
                    0 => "It is not for sale any more.".to_owned(),
                    _ => format!("It sells {} now.", offer.line()),
                };
                (vend.priced(offer)?, answer)
            }
            Act::Upgrade => {
                if at.1 != VENDING {
                    return Err(gone());
                }
                if state.economy.balance(account, &credit()) < UPGRADE {
                    return Err(ComfortError::conflict("You don't have enough gems."));
                }
                tile.fg = TileId(crate::base::num::convert(DIGIVEND)?);
                paid = Some(tx("vending upgrade")?.withdraw(account, &credit(), UPGRADE));
                (vend.clone(), "It is a DigiVend now.".to_owned())
            }
            Act::Buy(offer, packs, name, now) => {
                let seller = found.owner;
                if seller == account {
                    return Err(ComfortError::conflict("This is your own machine."));
                }
                let (next, count, gems) = vend.after_sale((offer, packs), name.clone(), now)?;
                let from = container.ok_or_else(gone)?;
                let what = item(offer.raw.into());
                let fits = held.count(what) + u64::from(count) <= u64::from(CAPACITY);
                if !fits || !held.can_add(&self.catalog, &ItemStack::new(what, count)) {
                    return Err(ComfortError::limit_exceeded(
                        "You don't have room in your backpack!",
                    ));
                }
                if state.economy.balance(account, &credit()) < gems {
                    return Err(ComfortError::conflict("You can't afford that many!"));
                }
                if state.economy.balance(seller, &credit()) + gems > MOST_GEMS {
                    return Err(ComfortError::conflict("The owner cannot hold more gems."));
                }
                let sale = tx("vending sale")?.pay(account, seller, &credit(), gems);
                paid = Some(sale.move_items(from, bag, what, count));
                let what = called(offer.raw, count);
                let text = format!("{name} bought {what} for {gems} gems in {id}.");
                owner = Some((seller, text));
                (next, format!("You bought {what} for {gems} gems."))
            }
        };
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let detail = TileDetail {
            container: container.filter(|_| next.stock > 0),
            ..Words::Vend(next.clone()).detail()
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
        Ok(Vended {
            cell: comfort_world::cell(tile),
            ticket,
            vend: next,
            answer,
            owner,
        })
    }

    /// DigiVends with something to sell whose name has all the words, the cheapest first. Only
    /// those in worlds that the player may enter.
    pub async fn machines(&self, viewer: AccountId, find: &str) -> Vec<Found> {
        let words: Vec<_> = find.split_whitespace().map(str::to_lowercase).collect();
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        let mut out = Vec::new();
        for (id, live) in &state.worlds {
            let world = &live.world;
            let revision = world.revision();
            let known = state.machines.entry(id.clone()).or_default();
            // Only worlds that changed are searched again.
            if known.0 != Some(revision) {
                let is = |p: &TilePos| {
                    let tile = world.tile(*p);
                    tile.is_some_and(|t| u32::from(t.fg.0) == DIGIVEND)
                };
                let places = world.details().keys().copied().filter(is).collect();
                *known = (Some(revision), places);
            }
            if known.1.is_empty() || world.access().require(viewer, Access::Visit).is_err() {
                continue;
            }
            for p in &known.1 {
                let Some(Words::Vend(vend)) = world.detail(*p).and_then(Words::read) else {
                    continue;
                };
                let name = blocks::name(vend.offer.raw).unwrap_or_default();
                let name = name.to_lowercase();
                if vend.sells() && words.iter().all(|w| name.contains(w.as_str())) {
                    out.push(Found {
                        world: id.clone(),
                        offer: vend.offer,
                        stock: vend.stock,
                    });
                }
            }
        }
        out.sort_by(|a, b| {
            let (a, b) = (a.offer, b.offer);
            let left = (a.raw, a.price * u64::from(b.pack));
            left.cmp(&(b.raw, b.price * u64::from(a.pack)))
        });
        out.truncate(MOST_FOUND);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::vending::tests::offer;
    use super::super::tests::{order, who, Dir};
    use super::*;
    use comfort::prelude::ComfortEngine;

    const AT: At = ((0, 0), 2);

    async fn has(ledger: &Ledger, n: u64) -> (u16, i32) {
        let (bag, gems, _) = ledger.bag(who(n)).await.unwrap();
        (
            bag.iter().find(|(raw, _)| *raw == 2).map_or(0, |b| b.1),
            gems,
        )
    }
    fn on() -> Options {
        Options {
            market: true,
            ..Options::default()
        }
    }
    /// A world of player 1 with a machine, which the tests make of dirt.
    async fn start(ledger: &Ledger, name: &str) -> ComfortResult<WorldId> {
        let id = WorldId::parse(name)?;
        ledger.purchase(who(1), order(1, 21, 0, 1)).await?;
        ledger.bag(who(2)).await?;
        let mut engine = ComfortEngine::new(Default::default())?;
        ledger.enter(engine.state_mut(), &id, Some(who(1))).await?;
        let cell = TileCell {
            fg_raw: 2,
            ..TileCell::AIR
        };
        let extra = Extra {
            words: Some(Words::Vend(Vend::default())),
            ..Extra::default()
        };
        let bag = vec![(2, 20), (18, 1), (32, 1)];
        ledger
            .change_later(who(1), &id, (0, 0), cell, &bag, extra)
            .await?;
        Ok(id)
    }
    fn buy(shown: Offer, packs: u32) -> Act {
        Act::Buy(shown, packs, "Bravo".into(), 7)
    }

    #[tokio::test]
    async fn goods_and_gems_change_hands_together_and_survive_a_crash() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(on()).await;
        let id = start(&ledger, "SHOP").await?;
        let act = |n, act| ledger.vend_later(who(n), &id, AT, act);
        assert!(act(2, Act::Stock(2, 1)).await.is_err());
        for bad in [
            Act::Stock(2, 21),
            Act::Stock(18, 1),
            Act::Empty,
            Act::Upgrade,
        ] {
            assert!(act(1, bad).await.is_err());
        }
        act(1, Act::Stock(2, 12)).await?;
        let shown = offer(2, 3, 10);
        assert!(act(2, buy(shown, 1)).await.is_err(), "no price yet");
        act(1, Act::Price(shown)).await?;
        assert!(act(1, buy(shown, 1)).await.is_err(), "own machine");
        assert!(act(2, buy(offer(2, 3, 9), 1)).await.is_err(), "old price");
        assert!(act(2, buy(shown, 5)).await.is_err(), "more than there are");
        // Two sales in one batch.
        act(2, buy(shown, 1)).await?;
        let sold = act(2, buy(shown, 2)).await?;
        assert_eq!(
            (sold.vend.stock, sold.vend.sold, sold.vend.earned),
            (3, 9, 30)
        );
        assert_eq!(sold.owner.map(|o| o.0), Some(who(1)));
        let after = [(8, 129), (9, 70)];
        assert_eq!([has(&ledger, 1).await, has(&ledger, 2).await], after);
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);

        // Recovery compares the totals of items and gems.
        let ledger = dir.open_with(on()).await;
        assert_eq!([has(&ledger, 1).await, has(&ledger, 2).await], after);
        let act = |n, act| ledger.vend_later(who(n), &id, AT, act);
        let bag = vec![(2, 9), (18, 1), (32, 1)];
        let dig = ledger.edit_later(who(1), &id, (0, 0), TileCell::AIR, &bag);
        assert!(dig.await.unwrap_err().message().contains("Empty it"));
        let last = act(2, buy(shown, 1)).await?.vend;
        assert_eq!((last.stock, last.offer), (0, shown));
        assert!(act(2, buy(shown, 1)).await.is_err() && act(1, Act::Empty).await.is_err());
        // Sold out, so it can be filled again, or sell something else, or be broken.
        assert!(act(1, Act::Stock(2, 3)).await?.vend.sells());
        act(1, Act::Empty).await?;
        assert_eq!(has(&ledger, 1).await, (8, 139));
        ledger
            .edit_later(who(1), &id, (0, 0), TileCell::AIR, &bag)
            .await?;
        assert!(ledger.store_edits().await.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn a_sale_that_is_not_stored_never_happened() -> ComfortResult<()> {
        let ledger = Ledger::unreliable(on()).await?;
        let id = start(&ledger, "SHOP2").await?;
        let act = |n, act| ledger.vend_later(who(n), &id, AT, act);
        let shown = offer(2, 1, 60);
        act(1, Act::Stock(2, 5)).await?;
        act(1, Act::Price(shown)).await?;
        assert!(act(2, buy(shown, 2)).await.is_err(), "too dear");
        assert!(ledger.store_edits().await.is_empty());
        let before = [has(&ledger, 1).await, has(&ledger, 2).await];
        ledger.fault(1);
        let sale = act(2, buy(shown, 1)).await?;
        assert_eq!(ledger.store_edits().await, [sale.ticket]);
        ledger.fault(0);
        assert_eq!([has(&ledger, 1).await, has(&ledger, 2).await], before);
        assert_eq!(act(2, buy(shown, 1)).await?.vend.stock, 4);
        assert_eq!(has(&ledger, 2).await, (1, 40));
        Ok(())
    }

    #[tokio::test]
    async fn an_upgrade_that_is_not_stored_is_not_found() -> ComfortResult<()> {
        let ledger = Ledger::unreliable(on()).await?;
        let id = start(&ledger, "SHOP4").await?;
        let act = |act| ledger.vend_later(who(1), &id, AT, act);
        act(Act::Stock(2, 5)).await?;
        act(Act::Price(offer(2, 1, 5))).await?;
        assert!(ledger.store_edits().await.is_empty());
        // The tests make machines of dirt, so this one is searched as a DigiVend by hand.
        let mut state = ledger.state.lock().await;
        let revision = state.worlds[&id].world.revision();
        let stale = (Some(revision + 1), vec![TilePos::new(0, 0)]);
        state.machines.insert(id.clone(), stale);
        drop(state);
        ledger.fault(1);
        let lost = act(Act::Price(offer(2, 1, 6))).await?;
        assert_eq!(ledger.store_edits().await, [lost.ticket]);
        ledger.fault(0);
        act(Act::Price(offer(2, 1, 7))).await?;
        assert_eq!(
            ledger.state.lock().await.worlds[&id].world.revision(),
            revision + 1
        );
        assert!(ledger.machines(who(1), "").await.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn nothing_is_sold_while_the_market_is_off() -> ComfortResult<()> {
        let ledger = Ledger::unreliable(Options::default()).await?;
        let id = start(&ledger, "SHOP3").await?;
        let stock = ledger.vend_later(who(1), &id, AT, Act::Stock(2, 5)).await;
        assert!(stock.is_err_and(|e| e.message().contains("market is off")));
        Ok(())
    }
}
