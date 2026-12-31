//! Battle pets. A pet is three items in a container, whose order tells its first power. It is in
//! a cage, which names the container, or on the leash of an account. So a pet is never in two
//! places, and moves in one entry with its cage.
use super::super::pets::{self, power, Act, Cage};
use super::cases::{gone, At};
use super::*;
use crate::base::{ContainerId, TileId};

/// A cage that changed, to be told once its batch is stored.
pub(in crate::listener) struct Caged {
    pub cell: TileCell,
    pub ticket: u64,
    pub cage: Cage,
    pub text: String,
    /// All gems of the player, if some were paid.
    pub purse: Option<i32>,
    /// A place on the leash, and the pet that is there now.
    pub leash: Option<(usize, Option<Cage>)>,
}

pub(in crate::listener) type Leash = [Option<[u16; 3]>; 2];

fn on_leash(state: &State, account: AccountId) -> impl Iterator<Item = &Container> {
    let all = state.economy.containers().owned_by(account);
    all.filter(|c| c.kind() == ContainerKind::Equipment)
}
fn dna(container: &Container) -> Option<[u16; 3]> {
    let raw = |s: &ItemStack| u16::try_from(s.item.get()).ok();
    let all: Vec<_> = container.stacks().filter_map(raw).collect();
    all.try_into().ok()
}

impl Ledger {
    pub async fn leash(&self, account: AccountId) -> Leash {
        let state = self.state.lock().await;
        let mut all = on_leash(&state, account).map(dna);
        [0, 1].map(|_| all.next().flatten())
    }

    /// The two places of a leash, which are made on first use.
    fn places(&self, state: &mut State, account: AccountId) -> ComfortResult<[ContainerId; 2]> {
        loop {
            let all: Vec<_> = on_leash(state, account).map(Container::id).collect();
            if let [a, b, ..] = all[..] {
                return Ok([a, b]);
            }
            let (_, prepared) = state.economy.prepare_container(|id| {
                Ok(Container::new(id, ContainerKind::Equipment, 3)?.owned_by(account))
            })?;
            self.absorb(state, prepared)?;
        }
    }

    pub async fn cage_later(
        &self,
        account: AccountId,
        id: &WorldId,
        at: At,
        act: Act,
    ) -> ComfortResult<Caged> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let refuse = |why: &str| ComfortError::conflict(why);
        let found = cases::spot(state, account, id, at)?;
        let Words::Cage(cage) = found.words else {
            return Err(gone());
        };
        if !found.manages {
            return Err(ComfortError::forbidden("only the owner opens a cage"));
        }
        let bag = self.open_bag(state, account)?;
        let leash = self.places(state, account)?;
        let inside = match found.container {
            Some(container) => container,
            None => self.empty_case(state)?,
        };
        // Within a batch the revision stays the same, but every payment has a receipt.
        let key = format!("cage:{}:{}", bag.get(), state.economy.receipts());
        let mut tx = TransactionBuilder::new(&key, "battle pet")?;
        let mut next = cage.clone();
        let (mut purse, mut moved) = (None, None);
        let has = |raw: u16| {
            let held = state.economy.containers().get(bag)?;
            Ok::<_, ComfortError>(held.contains(item(raw.into()), 1))
        };
        let text = match act {
            Act::Put(raw) => {
                let new = power(raw).ok_or_else(|| refuse("That would not make a good pet."))?;
                if !has(raw)? {
                    return Err(refuse("You don't have that any more."));
                }
                if cage.powers.contains(&raw) {
                    return Err(refuse("Your pet has this power already!"));
                }
                if cage.powers.len() >= 3 {
                    return Err(refuse("Your pet has three powers already."));
                }
                let mut cost = Bundle::default();
                if let Some(first) = cage.powers.first().and_then(|raw| power(*raw)) {
                    if first.element != new.element {
                        if !has(pets::CRISPR)? {
                            return Err(refuse(
                                "All powers of a pet need the same element, or CRISPR Technology.",
                            ));
                        }
                        cost = cost.item(item(pets::CRISPR.into()), 1);
                    }
                    let have = state.economy.balance(account, &credit());
                    let Some(left) = have.checked_sub(pets::SPLICE) else {
                        return Err(refuse("You don't have enough gems."));
                    };
                    cost = cost.money(&credit(), pets::SPLICE);
                    purse = Some(crate::base::num::convert(left)?);
                }
                tx = tx.charge(account, bag, &cost);
                tx = tx.move_items(bag, inside, item(raw.into()), 1);
                next.powers.push(raw);
                if next.name.is_empty() {
                    next.name = pets::some_name(raw).into();
                }
                format!("{} knows {} now!", next.name, new.name)
            }
            Act::Turn => {
                if cage.powers.len() < 2 {
                    return Err(refuse("Your pet needs more powers for that."));
                }
                if !has(pets::RESEQUENCER)? {
                    return Err(refuse("You need a Genetic Resequencer for that."));
                }
                let cost = Bundle::default().item(item(pets::RESEQUENCER.into()), 1);
                tx = tx.charge(account, bag, &cost);
                next.powers.rotate_left(1);
                format!("{} looks different now!", cage.name)
            }
            Act::Name(name) => {
                next = cage.named(&name)?;
                format!("Your pet is called {} now.", next.name)
            }
            Act::Leash => {
                let Ok(powers) = <[u16; 3]>::try_from(cage.powers.as_slice()) else {
                    return Err(refuse("A pet needs three powers for a Battle Leash."));
                };
                let free = |n: &usize| {
                    let place = state.economy.containers().get(leash[*n]);
                    place.is_ok_and(|c| c.stacks().next().is_none())
                };
                let Some(n) = [0, 1].into_iter().find(free) else {
                    return Err(refuse(
                        "Your leash is full. Put one of them into a cage first.",
                    ));
                };
                for raw in powers {
                    tx = tx.move_items(inside, leash[n], item(raw.into()), 1);
                }
                next = Cage::default();
                moved = Some((n, Some(cage.clone())));
                format!("{} is on your leash now.", cage.name)
            }
            Act::Bring(n, name, hurt) => {
                if !cage.powers.is_empty() {
                    return Err(refuse("There is a pet in this cage already."));
                }
                let from = *leash.get(n).ok_or_else(gone)?;
                let powers = dna(state.economy.containers().get(from)?).ok_or_else(gone)?;
                for raw in powers {
                    tx = tx.move_items(from, inside, item(raw.into()), 1);
                }
                next = Cage {
                    name,
                    powers: powers.to_vec(),
                    hurt,
                };
                moved = Some((n, None));
                format!("{} is in the cage now.", next.name)
            }
            Act::Free => {
                if cage.powers.is_empty() {
                    return Err(gone());
                }
                let cost = cage.powers.iter().fold(Bundle::default(), |all, raw| {
                    all.item(item((*raw).into()), 1)
                });
                tx = tx.charge(account, inside, &cost);
                next = Cage::default();
                format!("{} runs away!", cage.name)
            }
        };
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let detail = TileDetail {
            container: (!next.powers.is_empty()).then_some(inside),
            ..Words::Cage(next.clone()).detail()
        };
        let mut change = world.begin(1);
        change.set_detail(world, found.p, Some(detail))?;
        change.empties(found.p);
        let edit = world.stage(&change, Authority::Server)?;
        // A new name moves nothing.
        let prepared = match next.powers == cage.powers {
            true => {
                let items = state.economy.containers().begin();
                state.economy.prepare_terrain(items, edit.clone())?
            }
            false => {
                let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
                prepared.with_world(edit.clone())
            }
        };
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok(Caged {
            cell: comfort_world::cell(found.tile),
            ticket,
            cage: next,
            text,
            purse,
            leash: moved,
        })
    }

    /// A trainer who was beaten goes away and leaves a medal, or goes home without one. The flag
    /// tells whether the medal fits into the bag.
    pub async fn dismiss_later(
        &self,
        account: AccountId,
        id: &WorldId,
        ((x, y), raw): At,
        medal: bool,
    ) -> ComfortResult<(TileCell, u64, bool)> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        let tile = world.tile(p).filter(|t| u32::from(t.fg.0) == raw);
        let mut tile = tile.ok_or_else(gone)?;
        if !matches!(
            world.detail(p).and_then(Words::read),
            Some(Words::Trainer(_))
        ) {
            return Err(gone());
        }
        let all = state.economy.containers();
        let mut items = all.begin();
        let stack = ItemStack::new(item(pets::MEDAL.into()), 1);
        let held = all.get(bag)?;
        let fits =
            held.count(stack.item) < u64::from(CAPACITY) && held.can_add(&self.catalog, &stack);
        if medal && fits {
            items.add(all, &self.catalog, bag, stack)?;
        }
        tile.fg = TileId(0);
        let mut tx = world.begin(1);
        tx.set(world, p, tile)?;
        let edit = world.stage(&tx, Authority::Server)?;
        let prepared = state.economy.prepare_terrain(items, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok((comfort_world::cell(tile), ticket, medal && fits))
    }

    /// Goods for other goods.
    pub async fn barter_later(
        &self,
        account: AccountId,
        price: (u16, u32),
        (raw, count): (u16, u32),
    ) -> ComfortResult<u64> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let held = state.economy.containers().get(bag)?;
        if !held.contains(item(price.0.into()), price.1) {
            return Err(ComfortError::conflict("You can't afford this!"));
        }
        let what = item(raw.into());
        let stack = ItemStack::new(what, crate::base::num::convert(count)?);
        let full = held.count(what) + u64::from(count) > u64::from(CAPACITY);
        if full || !held.can_add(&self.catalog, &stack) {
            let text = "You don't have room in your backpack!";
            return Err(ComfortError::limit_exceeded(text));
        }
        let key = format!("barter:{}:{}", bag.get(), state.economy.receipts());
        let cost = Bundle::default().item(item(price.0.into()), price.1);
        let tx = TransactionBuilder::new(&key, "barter")?
            .charge(account, bag, &cost)
            .reward(account, bag, &Bundle::default().item(what, count));
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        self.absorb(state, prepared)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::{order, who, Dir};
    use super::*;
    use comfort::prelude::ComfortEngine;

    const AT: At = ((0, 0), 2);

    /// Clothes with a power that the item list of the tests does not have.
    const POUNCE: u16 = 1742;
    const WALLOW: u16 = 878;
    const HAIRBALL: u16 = 2032;
    const CHIRP: u16 = 876;

    pub fn toys() -> impl Iterator<Item = ComfortResult<ItemDefinition>> {
        const ALL: [u16; 7] = [
            POUNCE,
            WALLOW,
            HAIRBALL,
            CHIRP,
            pets::CRISPR,
            pets::RESEQUENCER,
            pets::MEDAL,
        ];
        ALL.iter().map(|raw| {
            let toy = ItemBuilder::new((*raw).into(), &format!("toy{raw}"), "Toy");
            toy.stack(CAPACITY as u16).build()
        })
    }
    /// A world of player 1 with a cage, which the tests make of dirt.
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
            words: Some(Words::Cage(Cage::default())),
            ..Extra::default()
        };
        let bag = vec![(2, 20), (18, 1), (32, 1)];
        ledger
            .change_later(who(1), &id, (0, 0), cell, &bag, extra)
            .await?;
        for raw in [POUNCE, WALLOW, HAIRBALL, CHIRP] {
            ledger.catch_later(who(1), (raw, 2)).await?;
        }
        Ok(id)
    }
    async fn has(ledger: &Ledger, raw: u16) -> u16 {
        let (bag, _, _) = ledger.bag(who(1)).await.unwrap();
        bag.iter().find(|b| b.0 == raw).map_or(0, |b| b.1)
    }

    #[tokio::test]
    async fn a_pet_is_made_and_moves_without_a_copy() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        let id = start(&ledger, "KENNEL").await?;
        let act = |n, act| ledger.cage_later(who(n), &id, AT, act);
        assert!(act(2, Act::Put(POUNCE)).await.is_err(), "a stranger");
        for bad in [Act::Put(2), Act::Leash, Act::Turn, Act::Free] {
            assert!(act(1, bad.clone()).await.is_err(), "{bad:?}");
        }
        ledger.sell_later(who(1), &[(2, 1)], 200).await?;
        let gems = ledger.bag(who(1)).await?.1;
        let first = act(1, Act::Put(POUNCE)).await?;
        assert_eq!(
            (first.cage.powers.as_slice(), first.purse),
            (&[POUNCE][..], None)
        );
        assert!(!first.cage.name.is_empty());
        assert!(act(1, Act::Put(POUNCE)).await.is_err(), "twice the same");
        assert!(act(1, Act::Leash).await.is_err(), "one power");
        let crossed = act(1, Act::Put(CHIRP)).await;
        assert!(crossed.err().unwrap().message().contains("CRISPR"));
        ledger.catch_later(who(1), (pets::CRISPR, 1)).await?;
        let second = act(1, Act::Put(CHIRP)).await?;
        assert_eq!(second.purse, Some(gems - 100));
        assert_eq!(has(&ledger, pets::CRISPR).await, 0);
        act(1, Act::Name("Rex 2".into())).await?;
        assert!(act(1, Act::Name("`4Rex".into())).await.is_err());
        act(1, Act::Put(WALLOW)).await?;
        assert!(act(1, Act::Put(HAIRBALL)).await.is_err(), "a fourth");
        ledger.catch_later(who(1), (pets::RESEQUENCER, 1)).await?;
        let turned = act(1, Act::Turn).await?;
        assert_eq!(turned.cage.powers, [CHIRP, WALLOW, POUNCE]);
        // Nobody breaks a cage with a pet in it.
        let bag = ledger.bag(who(1)).await?.0;
        let dig = ledger.edit_later(who(1), &id, (0, 0), TileCell::AIR, &bag);
        assert!(dig.await.is_err());

        let leashed = act(1, Act::Leash).await?;
        let (n, pet) = leashed.leash.unwrap();
        assert_eq!((n, pet.unwrap().name.as_str()), (0, "Rex 2"));
        assert!(leashed.cage.powers.is_empty());
        assert_eq!(
            ledger.leash(who(1)).await,
            [Some([CHIRP, WALLOW, POUNCE]), None]
        );
        assert_eq!(ledger.leash(who(2)).await, [None, None]);
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);

        // Recovery compares the totals of all items.
        let ledger = dir.open_with(Options::default()).await;
        assert_eq!(ledger.leash(who(1)).await[0], Some([CHIRP, WALLOW, POUNCE]));
        let act = |act| ledger.cage_later(who(1), &id, AT, act);
        assert!(act(Act::Bring(1, "Rex".into(), 0)).await.is_err());
        let back = act(Act::Bring(0, "Rex".into(), 30)).await?;
        assert_eq!((back.cage.hurt, back.cage.powers.len()), (30, 3));
        assert_eq!(ledger.leash(who(1)).await, [None, None]);
        assert!(act(Act::Bring(0, "Rex".into(), 30)).await.is_err());
        act(Act::Free).await?;
        assert!(act(Act::Free).await.is_err());
        let bag = ledger.bag(who(1)).await?.0;
        assert!(bag.contains(&(POUNCE, 1)));
        Ok(())
    }

    #[tokio::test]
    async fn a_trainer_leaves_one_medal() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        let id = start(&ledger, "MEDALS").await?;
        // A cage is no trainer.
        assert!(ledger.dismiss_later(who(1), &id, AT, true).await.is_err());
        let extra = Extra {
            words: Some(Words::Trainer(pets::Trainer::new(1))),
            ..Extra::default()
        };
        let cell = TileCell {
            fg_raw: 2,
            ..TileCell::AIR
        };
        let mut bag = ledger.bag(who(1)).await?.0;
        bag.iter_mut().find(|b| b.0 == 2).unwrap().1 -= 1;
        ledger
            .change_later(who(1), &id, (1, 0), cell, &bag, extra)
            .await?;
        let at = ((1, 0), 2);
        let (cell, _, got) = ledger.dismiss_later(who(1), &id, at, true).await?;
        assert_eq!((cell.fg_raw, got), (0, true));
        assert!(ledger.dismiss_later(who(1), &id, at, true).await.is_err());
        assert_eq!(has(&ledger, pets::MEDAL).await, 1);
        let buy = |price| ledger.barter_later(who(1), (pets::MEDAL, price), (WALLOW, 1));
        assert!(buy(2).await.is_err());
        buy(1).await?;
        assert!(buy(1).await.is_err());
        assert_eq!(
            (has(&ledger, pets::MEDAL).await, has(&ledger, WALLOW).await),
            (0, 3)
        );
        assert!(ledger.store_edits().await.is_empty());
        Ok(())
    }
}
