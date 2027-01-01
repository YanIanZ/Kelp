//! Items on the ground: joining, crowding, reach, full bags and totals.
use kelp_server::base::*;
use kelp_server::economy::*;
use kelp_server::entities::*;
use kelp_server::inventory::*;
use kelp_server::items::{ItemBuilder, ItemCatalog};
use kelp_server::testing::{account, currencies, item, items};
use kelp_server::worlds::*;

const ROCK: u64 = 10;

struct Place {
    e: Economy,
    world: World,
    rules: GroundRules,
    bags: [ContainerId; 2],
    ground: ContainerId,
}
impl Place {
    fn new(rules: GroundRules, rocks: u32) -> Self {
        let mut e = Economy::new(currencies());
        let bags = [1, 2].map(|n| {
            let new = |id| Ok(Container::new(id, ContainerKind::Backpack, 8)?.owned_by(account(n)));
            e.create_container(new).unwrap()
        });
        let new = |id| Container::new(id, ContainerKind::World, 1);
        let ground = e.create_container(new).unwrap();
        let give = Bundle::default().item(item(ROCK), rocks);
        let tx = TransactionBuilder::new("start", "test").unwrap();
        e.execute(&items(), tx.reward(account(1), bags[0], &give), 0)
            .unwrap();
        let world = World::new(
            WorldId::parse("MEADOW").unwrap(),
            Dimensions::new(20, 10).unwrap(),
        );
        Self {
            e,
            world,
            rules,
            bags,
            ground,
        }
    }
    fn try_drop(&self, count: u32, at: (u32, u32)) -> ComfortResult<GroundMove> {
        let all = (&self.world, &self.e, &items());
        let from = (self.bags[0], self.ground);
        self.rules.drop_items(all, from, (item(ROCK), count), at, 7)
    }
    fn try_take(&self, pile: u64, from: Vec2, hold: u32) -> ComfortResult<GroundMove> {
        let all = (&self.world, &self.e, &items());
        self.rules.pick_up(all, self.bags[1], pile, from, hold, 0)
    }
    /// Stores a move the way a server does, and checks that nothing was made or lost.
    fn commit(&mut self, step: GroundMove) -> Vec<Seen> {
        let prepared = match &step.edit {
            Some(edit) => self.e.prepare_terrain(step.items, edit.clone()),
            None => self.e.prepare_items(step.items),
        };
        self.e.commit(prepared.unwrap()).unwrap();
        if let Some(edit) = &step.edit {
            assert!(self.world.apply_edit(edit).unwrap());
        }
        check(&self.world, &self.e).unwrap();
        assert!(self.e.reconcile_items().is_empty());
        step.seen
    }
    fn drop(&mut self, count: u32, at: (u32, u32)) -> Vec<Seen> {
        let step = self.try_drop(count, at).unwrap();
        self.commit(step)
    }
    fn piles(&self) -> Vec<(u64, u32)> {
        let all = lying(&self.world, &self.e).unwrap();
        all.iter().map(|l| (l.pile, l.count)).collect()
    }
    fn rocks(&self, c: ContainerId) -> u64 {
        self.e.containers().get(c).unwrap().count(item(ROCK))
    }
}
/// Middle of a tile.
fn at(x: i32, y: i32) -> Vec2 {
    TilePos::new(x, y).center()
}

#[test]
fn equal_items_join_and_others_start_a_pile() {
    let most = u32::from(items().get(item(ROCK)).unwrap().max_stack);
    let mut p = Place::new(GroundRules::default(), 3 * most);
    let seen = p.drop(most - 5, (64, 64));
    assert!(matches!(seen[..], [Seen::New(l)] if (l.pile, l.x, l.y) == (1, 64, 64)));
    // The first pile is filled up, and the rest lies beside it.
    let seen = p.drop(8, (80, 48));
    assert!(matches!(seen[..], [Seen::Count(a), Seen::New(b)]
        if (a.pile, a.count, b.pile, b.count, b.x) == (1, most, 2, 3, 80)));
    // One pixel too far away.
    p.drop(1, (97, 65));
    assert_eq!(p.piles(), [(1, most), (2, 3), (3, 1)]);
    // What only adds to a pile changes no place.
    assert!(p.try_drop(1, (97, 65)).unwrap().edit.is_none());
}

#[test]
fn bad_places_amounts_and_items_are_refused() {
    let rules = GroundRules {
        crowd: 1,
        piles: 3,
        ..GroundRules::default()
    };
    let mut p = Place::new(rules, 50);
    for (count, at) in [
        (0, (64, 64)),
        (51, (64, 64)),
        (u32::MAX, (64, 64)),
        (1, (20 * 32, 64)),
        (1, (64, 10 * 32)),
        (1, (3_000_000_000, 3_000_000_000)),
    ] {
        assert!(p.try_drop(count, at).is_err(), "{count} {at:?}");
    }
    let wall = Tile::AIR.with_flag(TileFlags::SOLID);
    let mut tx = p.world.begin(1);
    tx.set(&p.world, TilePos::new(5, 2), wall).unwrap();
    p.world.commit(tx, Authority::Server).unwrap();
    // Three quarters of the pile would be inside the wall, then less than half.
    assert!(p.try_drop(1, (5 * 32 - 7, 64)).is_err());
    p.drop(1, (5 * 32 - 9, 64));
    p.drop(1, (32, 200));
    p.drop(1, (320, 200));
    let full = p.try_drop(1, (500, 200)).unwrap_err();
    assert_eq!(full.kind(), ErrorKind::LimitExceeded);
    // More of the same still fits.
    p.drop(1, (320, 200));
    assert_eq!(p.piles(), [(1, 1), (2, 1), (3, 2)]);
}

#[test]
fn walls_and_distance_keep_items_from_players() {
    let mut p = Place::new(GroundRules::default(), 10);
    p.drop(5, (10 * 32 + 8, 5 * 32 + 8));
    assert!(p.try_take(1, at(5, 5), 200).is_ok());
    assert!(p.try_take(1, at(4, 5), 200).is_err(), "too far");
    assert!(p.try_take(2, at(10, 5), 200).is_err());
    for x in [f32::NAN, f32::INFINITY] {
        assert!(p.try_take(1, Vec2::new(x, 5.0), 200).is_err());
    }
    // A closed chamber around the pile, except for a corner that nobody fits through.
    let mut tx = p.world.begin(8);
    for (x, y) in [(9, 5), (11, 5), (10, 4), (10, 6)] {
        let wall = Tile::AIR.with_flag(TileFlags::SOLID);
        tx.set(&p.world, TilePos::new(x, y), wall).unwrap();
    }
    p.world.commit(tx, Authority::Server).unwrap();
    assert!(p.try_take(1, at(8, 5), 200).is_err(), "through a wall");
    assert!(p.try_take(1, at(9, 4), 200).is_err(), "around a corner");
    assert!(p.try_take(1, at(10, 5), 200).is_ok());
}

#[test]
fn a_full_bag_takes_a_part_and_nobody_takes_twice() {
    let mut p = Place::new(GroundRules::default(), 50);
    p.drop(30, (64, 64));
    let step = p.try_take(1, at(2, 2), 20).unwrap();
    assert_eq!((step.count, step.edit.is_none()), (20, true));
    let same = p.try_take(1, at(2, 2), 20).unwrap();
    let seen = p.commit(step);
    assert!(matches!(seen[..], [Seen::Count(l)] if l.count == 10));
    assert!(p.e.prepare_items(same.items).is_err(), "taken only once");
    let full = p.try_take(1, at(2, 2), 20).unwrap_err();
    assert_eq!(full.kind(), ErrorKind::LimitExceeded);
    let step = p.try_take(1, at(2, 2), 200).unwrap();
    assert_eq!(p.commit(step), [Seen::Gone(1)]);
    assert_eq!((p.rocks(p.bags[1]), p.rocks(p.ground)), (30, 0));
    // The slot is free again, the number is not.
    let seen = p.drop(1, (64, 64));
    assert!(matches!(seen[..], [Seen::New(l)] if l.pile == 2));
}

#[test]
fn the_ground_is_saved_with_its_world_but_not_copied() {
    let mut p = Place::new(GroundRules::default(), 50);
    let base = p.world.clone();
    p.drop(30, (64, 64));
    let saved = World::from_snapshot(&p.world.to_snapshot().unwrap()).unwrap();
    assert_eq!(saved.ground(), p.world.ground());
    let delta = p.world.to_delta(base.revision()).unwrap();
    assert_eq!(base.with_delta(&delta).unwrap().ground(), p.world.ground());
    let copy = p.world.duplicate(WorldId::parse("COPY").unwrap());
    assert!(copy.ground().is_none());
    // Two piles cannot share the items of one slot.
    let ground = p.world.ground().unwrap();
    let twin = GroundEdit {
        container: ground.container(),
        piles: vec![(9, Some(ground.piles()[&1]))],
    };
    assert!(p.world.stage_ground(twin).is_err());
}

#[test]
fn rewards_lie_down_together_or_not_at_all() {
    let rules = GroundRules {
        crowd: 0,
        piles: 2,
        ..GroundRules::default()
    };
    let mut p = Place::new(rules, 9);
    p.drop(4, (64, 64));
    let reward = |raw, count, x| Reward {
        item: item(raw),
        count,
        x,
        y: 64,
    };
    let lay = |p: &Place, goods: &[Reward]| {
        let mut all = p.e.containers().begin();
        let what = (&p.world, &p.e, &items());
        let laid = p.rules.lay_out(what, &mut all, p.ground, goods, 0)?;
        ComfortResult::Ok((all, laid))
    };
    // One joins the pile. The other gets the last place, although it is crowded.
    let (all, (ground, seen)) = lay(&p, &[reward(ROCK, 1, 70), reward(2, 3, 70)]).unwrap();
    assert!(matches!(seen[..], [Seen::Count(a), Seen::New(b)] if (a.count, b.count) == (5, 3)));
    let mut tx = p.world.begin(1);
    tx.set(&p.world, TilePos::new(2, 2), Tile::AIR.with_damage(1))
        .unwrap();
    let mut edit = p.world.stage(&tx, Authority::Server).unwrap();
    let ground = ground.unwrap();
    p.world.join_ground(&mut edit, ground.clone()).unwrap();
    assert!(p.world.join_ground(&mut edit, ground).is_err());
    let prepared = p.e.prepare_terrain(all, edit.clone()).unwrap();
    p.e.commit(prepared).unwrap();
    p.world.apply_edit(&edit).unwrap();
    check(&p.world, &p.e).unwrap();
    assert!(p.e.reconcile_items().is_empty());
    // No room for the second one, so the first one is not laid down either.
    assert!(lay(&p, &[reward(ROCK, 1, 70), reward(1001, 1, 300)]).is_err());
    assert_eq!(p.piles(), [(1, 5), (2, 3)]);
    // Players may not add another kind where it is crowded.
    assert!(p.try_drop(1, (75, 64)).is_ok());
    p.rules.piles = 9;
    assert!(p.try_drop(1, (86, 64)).is_err());
}

#[test]
fn gems_lie_in_few_piles_and_a_full_purse_leaves_them() {
    for n in 0..400 {
        assert_eq!(coins(n).iter().sum::<u32>(), n);
    }
    assert_eq!(coins(187), [100, 50, 10, 10, 10, 5, 1, 1]);
    let catalog = ItemCatalog::new([ItemBuilder::new(GEMS.get(), "gems", "Gems")
        .stack(200)
        .untradable()
        .build()
        .unwrap()])
    .unwrap();
    let mut p = Place::new(GroundRules::default(), 1);
    let gems = |x| Reward {
        item: GEMS,
        count: 25,
        x,
        y: 64,
    };
    let mut all = p.e.containers().begin();
    let what = (&p.world, &p.e, &catalog);
    // Two close together and one far away.
    let goods = [gems(64), gems(70), gems(200)];
    let laid = p.rules.lay_out(what, &mut all, p.ground, &goods, 0);
    let edit = p.world.stage_ground(laid.unwrap().0.unwrap()).unwrap();
    let prepared = p.e.prepare_terrain(all, edit.clone()).unwrap();
    p.e.commit(prepared).unwrap();
    p.world.apply_edit(&edit).unwrap();
    check(&p.world, &p.e).unwrap();
    let mut amounts: Vec<_> = p.piles().iter().map(|(_, n)| *n).collect();
    amounts.sort_unstable();
    assert_eq!(amounts, [5, 10, 10, 50]);
    let fifty = p.piles().iter().find(|(_, n)| *n == 50).unwrap().0;
    let what = (&p.world, &p.e, &catalog);
    let take = |purse| {
        let bag = p.bags[1];
        p.rules.pick_up(what, bag, fifty, at(2, 2), 200, purse)
    };
    let refused = take(49).unwrap_err();
    assert_eq!(refused.kind(), ErrorKind::LimitExceeded);
    let step = take(50).unwrap();
    assert_eq!((step.gems, step.count), (50, 50));
    // They are destroyed, so moving them without paying is refused.
    assert!(p.e.prepare_items(step.items).is_err());
}
