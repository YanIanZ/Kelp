//! Goods inside of blocks. A tile names its container as long as something is in it, so an
//! empty one belongs to nobody and is used again. Bag, container and tile change in one entry.
use super::super::cases::{Case, Form, Thing};
use super::*;
use crate::base::ContainerId;
use crate::inventory::InventoryTransaction;

pub(super) type At = ((u32, u32), u32);

/// A block that keeps goods, before it changes.
pub(super) struct Spot {
    pub p: TilePos,
    pub tile: Tile,
    pub words: Words,
    pub container: Option<ContainerId>,
    pub owner: AccountId,
    /// The owner of the world and co-owners. Builders may not take what others put there.
    pub manages: bool,
}
struct Found {
    p: TilePos,
    tile: Tile,
    case: Case,
    container: Option<ContainerId>,
    manages: bool,
}

pub(super) fn gone() -> ComfortError {
    ComfortError::conflict("It is gone.")
}

/// Finds such a block for somebody who may be here.
pub(super) fn spot(state: &State, account: AccountId, id: &WorldId, at: At) -> ComfortResult<Spot> {
    let ((x, y), raw) = at;
    let world = &state.worlds.get(id).ok_or_else(gone)?.world;
    let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
    let tile = world.tile(p).filter(|t| u32::from(t.fg.0) == raw);
    let tile = tile.ok_or_else(gone)?;
    let detail = world.detail(p).ok_or_else(gone)?;
    let words = Words::read(detail).ok_or_else(gone)?;
    let owner = world.access().owner().ok_or_else(|| {
        ComfortError::conflict("This world needs an owner before it can keep items safe.")
    })?;
    world.access().require(account, Access::Visit)?;
    let manages = world.check_action(account, WorldAction::ManageSettings, None);
    Ok(Spot {
        p,
        tile,
        words,
        container: detail.container,
        owner,
        manages: manages.is_ok(),
    })
}
fn find(state: &State, account: AccountId, id: &WorldId, at: At) -> ComfortResult<Found> {
    let spot = spot(state, account, id, at)?;
    let Words::Case(case) = spot.words else {
        return Err(gone());
    };
    Ok(Found {
        p: spot.p,
        tile: spot.tile,
        case,
        container: spot.container,
        manages: spot.manages,
    })
}

impl Ledger {
    /// Moves something from a bag into a block.
    pub async fn put_later(
        &self,
        account: AccountId,
        id: &WorldId,
        at: At,
        thing: Thing,
    ) -> ComfortResult<(TileCell, u64, Case)> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        if matches!(thing.raw, 18 | 32) {
            return Err(ComfortError::conflict("You'd be sorry if you lost that!"));
        }
        if !(1..=CAPACITY).contains(&thing.count) {
            return Err(ComfortError::validation("There is nothing to put in."));
        }
        let found = find(state, account, id, at)?;
        let (what, count) = (item(thing.raw.into()), thing.count);
        let back = found.case.in_the_way(&thing).map(|t| t.raw);
        let next = found.case.with(thing, found.manages)?;
        let bag = self.open_bag(state, account)?;
        if !state.economy.containers().get(bag)?.contains(what, count) {
            return Err(ComfortError::conflict("You don't have that to give!"));
        }
        let into = match found.container {
            Some(container) => container,
            None => self.empty_case(state)?,
        };
        let all = state.economy.containers();
        let mut items = all.begin();
        items.transfer(all, &self.catalog, bag, into, what, count)?;
        if let Some(raw) = back {
            self.return_one(state, &mut items, (into, bag), raw)?;
        }
        let (cell, ticket) = self.keep_case(state, id, &found, (&next, into), items)?;
        Ok((cell, ticket, next))
    }

    /// One thing goes from a block to a bag, if there is room.
    fn return_one(
        &self,
        state: &State,
        items: &mut InventoryTransaction,
        (from, bag): (ContainerId, ContainerId),
        raw: u32,
    ) -> ComfortResult<()> {
        let (all, what) = (state.economy.containers(), item(raw.into()));
        let held = items.view(all, bag)?;
        let full = held.count(what) >= u64::from(CAPACITY);
        if full || !held.can_add(&self.catalog, &ItemStack::new(what, 1)) {
            return Err(ComfortError::limit_exceeded(
                "You don't have room to pick that up!",
            ));
        }
        items.transfer(all, &self.catalog, from, bag, what, 1)
    }

    /// A mannequin gets exactly `give` from a bag, which gets all that it wore. Returns that.
    pub async fn swap_later(
        &self,
        account: AccountId,
        id: &WorldId,
        at: At,
        give: Vec<Thing>,
    ) -> ComfortResult<(TileCell, u64, Case, Vec<Thing>)> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let found = find(state, account, id, at)?;
        if !found.manages || found.case.form != Form::Mannequin {
            return Err(ComfortError::forbidden("only the owner takes items"));
        }
        let mut next = found.case.clone();
        let wore = std::mem::take(&mut next.things);
        if wore.is_empty() && give.is_empty() {
            return Err(ComfortError::conflict("Neither of you wears anything."));
        }
        let bag = self.open_bag(state, account)?;
        let into = match found.container {
            Some(container) => container,
            None => self.empty_case(state)?,
        };
        let all = state.economy.containers();
        let mut items = all.begin();
        // The bag first loses what it gives, so that a full one can swap too. Places for
        // both outfits exist, because a container has more of them than a body.
        for thing in give {
            let what = item(thing.raw.into());
            if !items.view(all, bag)?.contains(what, 1) {
                return Err(ComfortError::conflict("You don't have that to give!"));
            }
            items.transfer(all, &self.catalog, bag, into, what, 1)?;
            next = next.with(thing, true)?;
        }
        for thing in &wore {
            self.return_one(state, &mut items, (into, bag), thing.raw)?;
        }
        let (cell, ticket) = self.keep_case(state, id, &found, (&next, into), items)?;
        Ok((cell, ticket, next, wore))
    }

    /// Writes on the sign of a mannequin.
    pub async fn caption_later(
        &self,
        account: AccountId,
        id: &WorldId,
        at: At,
        text: String,
    ) -> ComfortResult<(TileCell, u64, Case)> {
        super::super::signs::RULES.check(&text)?;
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let found = find(state, account, id, at)?;
        if !found.manages || found.case.form != Form::Mannequin {
            return Err(ComfortError::forbidden("only the owner writes here"));
        }
        let next = Case {
            text,
            ..found.case.clone()
        };
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let detail = TileDetail {
            container: found.container,
            ..Words::Case(next.clone()).detail()
        };
        let mut tx = world.begin(1);
        tx.set_detail(world, found.p, Some(detail))?;
        let edit = world.stage(&tx, Authority::Server)?;
        let items = state.economy.containers().begin();
        let prepared = state.economy.prepare_terrain(items, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok((comfort_world::cell(found.tile), ticket, next))
    }

    /// Moves what fits of `wanted` into a bag. Something that is not there any more is left out.
    pub async fn take_later(
        &self,
        account: AccountId,
        id: &WorldId,
        at: At,
        wanted: &[Thing],
    ) -> ComfortResult<(TileCell, u64, Case, Vec<Thing>)> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let found = find(state, account, id, at)?;
        if !found.manages {
            return Err(ComfortError::forbidden("only the owner takes items"));
        }
        let from = found.container.ok_or_else(gone)?;
        let bag = self.open_bag(state, account)?;
        let all = state.economy.containers();
        let mut items = all.begin();
        let (mut next, mut taken, mut full) = (found.case.clone(), Vec::new(), false);
        for thing in wanted {
            let Some(place) = next.things.iter().position(|t| t == thing) else {
                continue;
            };
            let what = item(thing.raw.into());
            let held = items.view(all, bag)?;
            let more = held.count(what) + u64::from(thing.count);
            let stack = ItemStack::new(what, thing.count);
            if more > u64::from(CAPACITY) || !held.can_add(&self.catalog, &stack) {
                full = true;
                continue;
            }
            items.transfer(all, &self.catalog, from, bag, what, thing.count)?;
            taken.push(next.things.remove(place));
        }
        if taken.is_empty() {
            return Err(match full {
                true => ComfortError::limit_exceeded("You don't have room to pick that up!"),
                false => gone(),
            });
        }
        let (cell, ticket) = self.keep_case(state, id, &found, (&next, from), items)?;
        Ok((cell, ticket, next, taken))
    }

    fn keep_case(
        &self,
        state: &mut State,
        id: &WorldId,
        found: &Found,
        (case, container): (&Case, ContainerId),
        items: InventoryTransaction,
    ) -> ComfortResult<(TileCell, u64)> {
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let detail = TileDetail {
            container: (!case.things.is_empty()).then_some(container),
            ..Words::Case(case.clone()).detail()
        };
        let mut tx = world.begin(1);
        tx.set_detail(world, found.p, Some(detail))?;
        tx.empties(found.p);
        let edit = world.stage(&tx, Authority::Server)?;
        let prepared = state.economy.prepare_terrain(items, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok((comfort_world::cell(found.tile), ticket))
    }

    pub(super) fn empty_case(&self, state: &mut State) -> ComfortResult<ContainerId> {
        let empty =
            |c: &&Container| c.kind() == ContainerKind::Chest && c.stacks().next().is_none();
        let free = state.economy.containers().iter().find(empty);
        if let Some(container) = free.map(Container::id) {
            return Ok(container);
        }
        let slots = Form::Gifts.places();
        let (container, prepared) = state
            .economy
            .prepare_container(|id| Container::new(id, ContainerKind::Chest, slots))?;
        self.absorb(state, prepared)?;
        Ok(container)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::cases::tests::thing;
    use super::super::tests::{order, who, Dir};
    use super::*;
    use crate::base::TileRect;
    use comfort::prelude::ComfortEngine;

    const AT: At = ((0, 0), 2);

    async fn dirt(ledger: &Ledger, n: u64) -> u16 {
        let (bag, _, _) = ledger.bag(who(n)).await.unwrap();
        bag.iter().find(|(raw, _)| *raw == 2).map_or(0, |b| b.1)
    }
    /// A world of player 1 with such a block, which the tests make of dirt.
    async fn start(ledger: &Ledger, name: &str, form: Form) -> ComfortResult<WorldId> {
        let id = WorldId::parse(name)?;
        for n in 1..3 {
            ledger.purchase(who(n), order(1, 21, 0, 1)).await?;
        }
        let mut engine = ComfortEngine::new(Default::default())?;
        ledger.enter(engine.state_mut(), &id, Some(who(1))).await?;
        let cell = TileCell {
            fg_raw: 2,
            ..TileCell::AIR
        };
        let extra = Extra {
            words: Some(Words::Case(Case::new(form))),
            ..Extra::default()
        };
        let bag = vec![(2, 20), (18, 1), (32, 1)];
        ledger
            .change_later(who(1), &id, (0, 0), cell, &bag, extra)
            .await?;
        Ok(id)
    }
    async fn inside(ledger: &Ledger, id: &WorldId) -> Vec<Thing> {
        match ledger.words(id, (0, 0)).await {
            Some(Words::Case(case)) => case.things,
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn gifts_survive_a_crash_and_are_taken_once_by_the_owner() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        let id = start(&ledger, "GIFTS", Form::Gifts).await?;
        let gift = thing(2, 2, 5);
        ledger.put_later(who(2), &id, AT, gift.clone()).await?;
        ledger.put_later(who(2), &id, AT, gift.clone()).await?;
        for (what, count) in [(2, 0), (2, 12), (2, 201), (10, 1), (18, 1)] {
            let bad = thing(2, what, count);
            assert!(ledger.put_later(who(2), &id, AT, bad).await.is_err());
        }
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);

        // Recovery compares the totals of all items.
        let ledger = dir.open_with(Options::default()).await;
        assert_eq!(inside(&ledger, &id).await, [gift.clone(), gift.clone()]);
        assert_eq!((dirt(&ledger, 1).await, dirt(&ledger, 2).await), (20, 11));
        let all = [gift.clone(), gift.clone(), gift.clone()];
        let thief = ledger.take_later(who(2), &id, AT, &all).await.unwrap_err();
        assert_eq!(thief.kind(), crate::base::ErrorKind::Forbidden);
        // Nothing can break or replace it, not even many blocks at once.
        let bag = vec![(2, 21), (18, 1), (32, 1)];
        let dig = ledger.edit_later(who(1), &id, (0, 0), TileCell::AIR, &bag);
        assert!(dig.await.unwrap_err().message().contains("Empty it"));
        let rect = TileRect::new(TilePos::new(0, 0), 3, 1);
        let fill = ledger.fill_later(who(1), &id, rect, None, |_, _| false);
        assert!(fill.await.unwrap_err().message().contains("Empty it"));
        // A wall behind it is fine.
        let taken = ledger.take_later(who(1), &id, AT, &all).await?;
        assert_eq!((taken.3.len(), taken.2.things.len()), (2, 0));
        assert!(ledger.take_later(who(1), &id, AT, &all).await.is_err());
        assert_eq!(dirt(&ledger, 1).await, 30);
        let bag = vec![(2, 31), (18, 1), (32, 1)];
        ledger
            .edit_later(who(1), &id, (0, 0), TileCell::AIR, &bag)
            .await?;
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);
        let ledger = dir.open_with(Options::default()).await;
        assert_eq!((dirt(&ledger, 1).await, dirt(&ledger, 2).await), (31, 11));
        assert!(ledger.words(&id, (0, 0)).await.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn a_mannequin_swaps_all_or_nothing_and_keeps_its_sign() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        let id = start(&ledger, "DRESSED", Form::Mannequin).await?;
        ledger.purchase(who(1), order(2, 0, 1, 1)).await?;
        let on = |raw, slot| Thing {
            slot: Some(slot),
            ..thing(1, raw, 1)
        };
        let rocks = || async {
            let (bag, _, _) = ledger.bag(who(1)).await.unwrap();
            bag.iter().find(|(raw, _)| *raw == 10).map_or(0, |b| b.1)
        };
        // Dirt and rock stand for two shirts here.
        ledger.put_later(who(1), &id, AT, on(2, 1)).await?;
        let (_, _, case) = ledger.put_later(who(1), &id, AT, on(10, 1)).await?;
        assert_eq!(
            (case.things.as_slice(), rocks().await),
            (&[on(10, 1)][..], 0)
        );
        assert_eq!(dirt(&ledger, 1).await, 20);
        let text = "For sale".to_owned();
        let stranger = ledger.caption_later(who(2), &id, AT, text.clone()).await;
        assert!(stranger.is_err());
        ledger.caption_later(who(1), &id, AT, text.clone()).await?;
        // Nobody else swaps, and nothing moves if one part is missing.
        let theirs = ledger.swap_later(who(2), &id, AT, vec![on(2, 1)]).await;
        assert!(theirs.is_err());
        let missing = vec![on(2, 1), on(10, 2)];
        assert!(ledger.swap_later(who(1), &id, AT, missing).await.is_err());
        assert_eq!((dirt(&ledger, 1).await, rocks().await), (20, 0));
        let swapped = ledger.swap_later(who(1), &id, AT, vec![on(2, 3)]).await?;
        assert_eq!(
            (swapped.2.things, swapped.3),
            (vec![on(2, 3)], vec![on(10, 1)])
        );
        assert_eq!((dirt(&ledger, 1).await, rocks().await), (19, 1));
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);
        let ledger = dir.open_with(Options::default()).await;
        let words = ledger.words(&id, (0, 0)).await;
        let Some(Words::Case(case)) = words else {
            panic!("{words:?}")
        };
        assert_eq!((case.text, case.things), (text, vec![on(2, 3)]));
        // The bare mannequin keeps its sign, and two who wear nothing cannot swap.
        ledger.swap_later(who(1), &id, AT, Vec::new()).await?;
        assert!(ledger
            .swap_later(who(1), &id, AT, Vec::new())
            .await
            .is_err());
        assert_eq!(dirt(&ledger, 1).await, 20);
        Ok(())
    }

    #[tokio::test]
    async fn what_does_not_fit_or_is_not_stored_stays_where_it_was() -> ComfortResult<()> {
        let ledger = Ledger::unreliable(Options::default()).await?;
        let id = start(&ledger, "GIFTS2", Form::Gifts).await?;
        let other = start(&ledger, "GIFTS3", Form::Display).await;
        assert!(other.is_err(), "the bag of the first world is used up");
        let gift = thing(2, 2, 5);
        ledger.put_later(who(2), &id, AT, gift.clone()).await?;
        assert!(ledger.store_edits().await.is_empty());
        ledger.fault(1);
        let one = [gift.clone()];
        let took = ledger.take_later(who(1), &id, AT, &one).await?;
        assert_eq!(ledger.store_edits().await, [took.1]);
        ledger.fault(0);
        assert_eq!(inside(&ledger, &id).await, one);
        assert_eq!(dirt(&ledger, 1).await, 20);
        // Twenty more would be 200 and fit. One more does not.
        ledger.purchase(who(1), order(2, 178, 0, 1)).await?;
        let full = ledger.take_later(who(1), &id, AT, &one).await.unwrap_err();
        assert_eq!(full.kind(), crate::base::ErrorKind::LimitExceeded);
        ledger.trash_later(who(1), (2, 3)).await?;
        ledger.take_later(who(1), &id, AT, &one).await?;
        assert_eq!(dirt(&ledger, 1).await, 200);
        // The container is used again.
        let count = |state: &State| state.economy.containers().iter().count();
        let before = count(&*ledger.state.lock().await);
        ledger.put_later(who(2), &id, AT, gift).await?;
        assert_eq!(count(&*ledger.state.lock().await), before);
        Ok(())
    }
}
