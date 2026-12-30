//! Items that lie in worlds. Bag, container of the world and places change in one entry.
use super::*;
use crate::base::{ContainerId, Vec2};
use crate::entities::{lying, GroundMove, GroundRules, Lying, Reward, Seen};
use crate::worlds::GroundEdit;

const RULES: GroundRules = GroundRules {
    stack: CAPACITY,
    piles: 512,
    crowd: 20,
    near: 16,
    reach: 5,
};
/// Slots of a new container. It grows when they are full.
const FIRST_SLOTS: usize = 8;

/// Lays down what a tile leaves, without storing it.
pub(super) fn lay_out(
    all: (&World, &Economy, &ItemCatalog),
    items: &mut crate::inventory::InventoryTransaction,
    ground: ContainerId,
    leaves: &[Left],
) -> ComfortResult<(Option<GroundEdit>, Vec<Seen>)> {
    let reward = |l: &Left| Reward {
        item: item(l.raw.into()),
        count: l.count,
        x: l.at.0,
        y: l.at.1,
    };
    let goods: Vec<_> = leaves.iter().map(reward).collect();
    RULES.lay_out(all, items, ground, &goods, now_ms())
}

/// A move that is not stored yet.
#[derive(Debug)]
pub(in crate::listener) struct Moved {
    pub seen: Vec<Seen>,
    pub count: u32,
    pub ticket: u64,
}

impl Ledger {
    /// Everything on the ground of a world, including what is not stored yet.
    pub async fn lying(&self, id: &WorldId) -> ComfortResult<Vec<Lying>> {
        let state = self.state.lock().await;
        let live = state.worlds.get(id);
        live.map_or(Ok(Vec::new()), |l| lying(&l.world, &state.economy))
    }

    /// Lays items from a bag down at a place in pixels.
    pub async fn drop_later(
        &self,
        account: AccountId,
        id: &WorldId,
        (raw, count): (u32, u32),
        at: (u32, u32),
    ) -> ComfortResult<Moved> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let ground = self.ground_of(state, id)?;
        let world = &state.worlds[id].world;
        let all = (world, &state.economy, &self.catalog);
        let what = (item(raw.into()), count);
        let step = RULES.drop_items(all, (bag, ground), what, at, now_ms())?;
        self.settle_ground(state, id, step)
    }

    /// Takes what fits from a pile. `from` is where the server knows the player to be.
    pub async fn pick_later(
        &self,
        account: AccountId,
        id: &WorldId,
        pile: u64,
        from: Vec2,
    ) -> ComfortResult<Moved> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let world = &state.worlds.get(id).ok_or_else(missing)?.world;
        let all = (world, &state.economy, &self.catalog);
        let step = RULES.pick_up(all, bag, pile, from, CAPACITY)?;
        self.settle_ground(state, id, step)
    }

    /// Destroys items for good. The receipt says who did it.
    pub async fn trash_later(
        &self,
        account: AccountId,
        (raw, count): (u32, u32),
    ) -> ComfortResult<u64> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        if matches!(raw, 18 | 32) {
            return Err(ComfortError::forbidden("You'd be sorry if you lost that!"));
        }
        let bag = self.open_bag(state, account)?;
        let gone = Bundle::default().item(item(raw.into()), count);
        // Revisions of a bag never repeat, so neither do these keys.
        let held = state.economy.containers().get(bag)?.revision();
        let key = format!("trash:{}:{held}", bag.get());
        let tx = TransactionBuilder::new(&key, "trashed")?.charge(account, bag, &gone);
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        self.absorb(state, prepared)
    }

    fn settle_ground(
        &self,
        state: &mut State,
        id: &WorldId,
        step: GroundMove,
    ) -> ComfortResult<Moved> {
        let prepared = match &step.edit {
            Some(edit) => state.economy.prepare_terrain(step.items, edit.clone())?,
            None => state.economy.prepare_items(step.items)?,
        };
        let ticket = self.absorb(state, prepared)?;
        if let Some(edit) = &step.edit {
            let live = state.worlds.get_mut(id).ok_or_else(missing)?;
            live.world.apply_edit(edit)?;
        }
        Ok(Moved {
            seen: step.seen,
            count: step.count,
            ticket,
        })
    }

    /// The container of a world. A new one is only tied to the world by the first pile, so
    /// one that was left over is used before another is made.
    pub(super) fn ground_of(&self, state: &mut State, id: &WorldId) -> ComfortResult<ContainerId> {
        let world = &state.worlds.get(id).ok_or_else(missing)?.world;
        if let Some(ground) = world.ground() {
            return Ok(ground.container());
        }
        let grounds = state.worlds.values().filter_map(|l| l.world.ground());
        let used: BTreeSet<_> = grounds.map(|g| g.container()).collect();
        let free = |c: &&Container| c.kind() == ContainerKind::World && !used.contains(&c.id());
        let free = state.economy.containers().iter().find(free);
        if let Some(container) = free.map(Container::id) {
            return Ok(container);
        }
        let (container, prepared) = state
            .economy
            .prepare_container(|id| Container::new(id, ContainerKind::World, FIRST_SLOTS))?;
        self.absorb(state, prepared)?;
        Ok(container)
    }
}

fn missing() -> ComfortError {
    ComfortError::not_found("live world")
}

#[cfg(test)]
mod tests {
    use super::super::tests::{order, who, Dir};
    use super::*;
    use comfort::prelude::{ComfortConfig, ComfortEngine};

    const HERE: Vec2 = Vec2 { x: 3.5, y: 3.5 };

    async fn world(ledger: &Ledger, name: &str) -> ComfortResult<WorldId> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let id = WorldId::parse(name)?;
        ledger.enter(engine.state_mut(), &id, None).await?;
        Ok(id)
    }
    async fn dirt(ledger: &Ledger, n: u64) -> u16 {
        let (bag, _, _) = ledger.bag(who(n)).await.unwrap();
        bag.iter().find(|(raw, _)| *raw == 2).map_or(0, |b| b.1)
    }

    #[tokio::test]
    async fn items_lie_where_they_were_dropped_after_a_crash() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        let id = world(&ledger, "GROUND1").await?;
        ledger.purchase(who(1), order(1, 30, 0, 1)).await?;
        ledger.drop_later(who(1), &id, (2, 10), (100, 100)).await?;
        ledger.drop_later(who(1), &id, (2, 5), (110, 100)).await?;
        ledger.drop_later(who(1), &id, (2, 4), (200, 100)).await?;
        assert!(ledger.store_edits().await.is_empty());
        let before = ledger.lying(&id).await?;
        let counts: Vec<_> = before.iter().map(|l| (l.pile, l.count, l.x)).collect();
        assert_eq!(counts, [(1, 15, 100), (2, 4, 200)]);
        drop(ledger);

        let ledger = dir.open_with(Options::default()).await;
        assert_eq!(ledger.lying(&id).await?, before);
        assert_eq!(dirt(&ledger, 1).await, 11);
        // Folding it into snapshots changes nothing.
        ledger.shut().await?;
        let ledger = dir.open_with(Options::default()).await;
        assert_eq!(ledger.lying(&id).await?, before);
        // Another player takes one pile, and only once.
        let got = ledger.pick_later(who(2), &id, 1, HERE).await?;
        assert_eq!((got.count, got.seen), (15, vec![Seen::Gone(1)]));
        assert!(ledger.pick_later(who(3), &id, 1, HERE).await.is_err());
        assert!(ledger.store_edits().await.is_empty());
        // The next pile uses the slot again, but not the number.
        let next = ledger.drop_later(who(1), &id, (2, 1), (100, 100)).await?;
        assert!(matches!(next.seen[..], [Seen::New(l)] if l.pile == 3));
        assert!(ledger.pick_later(who(3), &id, 1, HERE).await.is_err());
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);
        let ledger = dir.open_with(Options::default()).await;
        assert_eq!((dirt(&ledger, 1).await, dirt(&ledger, 2).await), (10, 15));
        assert_eq!(ledger.lying(&id).await?.len(), 2);
        Ok(())
    }

    #[tokio::test]
    async fn a_drop_that_is_not_stored_returns_to_the_bag() -> ComfortResult<()> {
        let ledger = Ledger::unreliable(Options::default()).await?;
        let id = world(&ledger, "GROUND2").await?;
        ledger.purchase(who(1), order(1, 20, 0, 1)).await?;
        ledger.drop_later(who(1), &id, (2, 5), (100, 100)).await?;
        assert!(ledger.store_edits().await.is_empty());
        // The write fails before it takes effect.
        ledger.fault(1);
        let new = ledger.drop_later(who(1), &id, (2, 5), (300, 100)).await?;
        let taken = ledger.pick_later(who(2), &id, 1, HERE).await?;
        assert_eq!(new.ticket, taken.ticket);
        assert_eq!(ledger.store_edits().await, [new.ticket]);
        ledger.fault(0);
        let lying = ledger.lying(&id).await?;
        assert!(matches!(lying[..], [l] if (l.pile, l.count) == (1, 5)));
        assert_eq!((dirt(&ledger, 1).await, dirt(&ledger, 2).await), (15, 0));
        // The world goes on from there.
        ledger.pick_later(who(2), &id, 1, HERE).await?;
        assert!(ledger.store_edits().await.is_empty());
        assert_eq!(dirt(&ledger, 2).await, 5);
        Ok(())
    }

    #[tokio::test]
    async fn worlds_keep_their_own_ground_and_trash_is_gone() -> ComfortResult<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(Options::default()).await;
        let (one, two) = (
            world(&ledger, "GROUND3").await?,
            world(&ledger, "GROUND4").await?,
        );
        ledger.purchase(who(1), order(1, 20, 0, 1)).await?;
        // A refused first drop leaves a container that the next world uses.
        assert!(ledger
            .drop_later(who(1), &one, (18, 1), (100, 100))
            .await
            .is_err());
        ledger.drop_later(who(1), &two, (2, 3), (100, 100)).await?;
        ledger.drop_later(who(1), &one, (2, 4), (100, 100)).await?;
        assert_eq!(ledger.lying(&one).await?[0].count, 4);
        assert_eq!(ledger.lying(&two).await?[0].count, 3);
        assert!(ledger.trash_later(who(1), (32, 1)).await.is_err());
        assert!(ledger.trash_later(who(1), (2, 14)).await.is_err());
        ledger.trash_later(who(1), (2, 6)).await?;
        ledger.trash_later(who(1), (2, 6)).await?;
        assert!(ledger.store_edits().await.is_empty());
        drop(ledger);
        // Recovery compares all totals.
        let ledger = dir.open_with(Options::default()).await;
        assert_eq!(dirt(&ledger, 1).await, 1);
        Ok(())
    }
}
