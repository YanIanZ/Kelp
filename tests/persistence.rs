//! Durable commits and recovery through Comfort's write-ahead log.
use comfort::prelude::*;
use kelp_server::base::{ContainerId, Dimensions, Seed, TileId, TilePos, TileRect};
use kelp_server::economy::*;
use kelp_server::gameplay::{Field, LootTableBuilder};
use kelp_server::integrations::{comfort_world, nemo::*};
use kelp_server::inventory::*;
use kelp_server::players::PlayerSnapshot;
use kelp_server::storage::*;
use kelp_server::testing::{self, account, item, pearl};
use kelp_server::worlds::{editing::*, generation::*, *};

struct Wal(std::path::PathBuf);
impl Wal {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("kelp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn file(&self) -> std::path::PathBuf {
        self.0.join("state.wal")
    }
    fn open(&self) -> WalStorage {
        WalStorage::open_wal(self.file()).unwrap()
    }
}
impl Drop for Wal {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn chest(owner: u64) -> impl FnOnce(ContainerId) -> ComfortResult<Container> {
    move |id| Ok(Container::new(id, ContainerKind::Chest, 8)?.owned_by(account(owner)))
}

#[tokio::test]
async fn economy_survives_a_crash_at_every_log_position() {
    let wal = Wal::new("crash");
    let catalog = testing::items();
    let mut states = Vec::new();
    {
        let store = wal.open();
        let repo = Repository::new(&store);
        let mut e = repo
            .load_economy(testing::currencies(), &catalog)
            .await
            .unwrap();
        states.push(e.clone());
        let mut bags = Vec::new();
        for owner in [1, 1, 2] {
            let (id, p) = e.prepare_container(chest(owner)).unwrap();
            repo.commit(&mut e, p).await.unwrap();
            bags.push(id);
            states.push(e.clone());
        }
        let grant = TransactionBuilder::new("grant", "test").unwrap().reward(
            account(1),
            bags[0],
            &Bundle::default().money(&pearl(), 500).item(item(10), 90),
        );
        let p = e.prepare(&catalog, grant, 0).unwrap();
        repo.commit(&mut e, p).await.unwrap();
        states.push(e.clone());
        for i in 0..6 {
            // Alternate item rearrangement, sales and a checkpoint.
            let p = if i % 2 == 0 {
                let mut tx = e.containers().begin();
                tx.transfer(e.containers(), &catalog, bags[0], bags[1], item(10), 5)
                    .unwrap();
                e.prepare_items(tx).unwrap()
            } else {
                let sale = TransactionBuilder::new(&format!("sale{i}"), "test")
                    .unwrap()
                    .pay(account(1), account(2), &pearl(), 40)
                    .move_items(bags[1], bags[2], item(10), 3);
                e.prepare(&catalog, sale, i).unwrap()
            };
            repo.commit(&mut e, p).await.unwrap();
            states.push(e.clone());
            if i == 3 {
                repo.checkpoint(&e).await.unwrap();
            }
        }
        // Failed operations leave no trace in the log.
        let mut make = e.containers().begin();
        make.add(
            e.containers(),
            &catalog,
            bags[0],
            ItemStack::new(item(10), 1),
        )
        .unwrap();
        assert!(e.prepare_items(make).is_err());
    }
    let log = std::fs::read(wal.file()).unwrap();
    let lines: Vec<_> = log
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(|(i, _)| i + 1)
        .collect();
    assert!(lines.len() > 15);
    // Cut the log after every record and in the middle of the next one.
    let cut = Wal::new("cut");
    let mut last = 0;
    for (n, end) in std::iter::once(0).chain(lines).enumerate() {
        for extra in [0, 7] {
            std::fs::write(cut.file(), &log[..(end + extra).min(log.len())]).unwrap();
            let store = cut.open();
            let e = Repository::new(&store)
                .load_economy(testing::currencies(), &catalog)
                .await
                .unwrap_or_else(|x| panic!("record {n}: {x}"));
            let position = states
                .iter()
                .position(|s| *s == e)
                .unwrap_or_else(|| panic!("record {n}: unknown state"));
            assert!(position >= last, "record {n} went back in time");
            last = position;
        }
    }
    assert_eq!(
        last,
        states.len() - 1,
        "every committed change is recovered"
    );
}

#[tokio::test]
async fn stale_writers_are_rejected() {
    let store = WalStorage::in_memory();
    let repo = Repository::new(&store);
    let catalog = testing::items();
    // Two servers accidentally share one store.
    let mut a = repo
        .load_economy(testing::currencies(), &catalog)
        .await
        .unwrap();
    let mut b = a.clone();
    let (_, p) = a.prepare_container(chest(1)).unwrap();
    repo.commit(&mut a, p).await.unwrap();
    let (_, p) = b.prepare_container(chest(2)).unwrap();
    assert!(repo.commit(&mut b, p).await.is_err());
    assert_eq!((a.revision(), b.revision()), (1, 0));

    let [bag, worn] = [1, 2].map(|n| ContainerId::new(n).unwrap());
    let p = PlayerSnapshot::new(account(1), "Kai", bag, worn, 0).unwrap();
    let v1 = repo.save_player(&p, Version::NEW).await.unwrap();
    assert!(repo.save_player(&p, Version::NEW).await.is_err());
    let v2 = repo.save_player(&p, v1).await.unwrap();
    assert!(repo.save_player(&p, v1).await.is_err());
    assert_eq!(repo.load_player(account(1)).await.unwrap(), Some((p, v2)));
    assert!(repo.load_player(account(2)).await.unwrap().is_none());
}

#[tokio::test]
async fn worlds_are_saved_whole_and_incrementally() {
    let store = WalStorage::in_memory();
    let repo = Repository::new(&store);
    let mut w = WorldGenerator::new()
        .world("REEF")
        .seed(4)
        .dimensions(200, 120)
        .enable_all()
        .generate()
        .unwrap()
        .world;
    assert!(repo.save_world_delta(&w).await.is_err(), "needs a base");
    let v = repo.save_world(&w, Version::NEW).await.unwrap();
    w.mark_saved();
    let mut e = Editor::new(Authority::Server, 1000);
    let id = w.id().clone();
    for x in [5, 90, 150] {
        e.draw(
            &mut w,
            Shape::circle(TilePos::new(x, 20), 4, true),
            Tile::solid(kelp_server::base::TileId(10)),
            &Mask::default(),
            0,
        )
        .unwrap();
        repo.save_world_delta(&w).await.unwrap();
        assert_eq!(repo.load_world(&id).await.unwrap().unwrap().0, w);
    }
    // After a new full snapshot the old delta must no longer apply.
    let v2 = repo.save_world(&w, v).await.unwrap();
    assert!(repo.save_world(&w, v).await.is_err());
    let (loaded, version) = repo.load_world(&id).await.unwrap().unwrap();
    assert_eq!((loaded, version), (w, v2));
    assert_eq!(
        store.list_keys("world", "REEF", 99).await.unwrap().len(),
        2,
        "old parts are deleted"
    );
}

#[tokio::test]
async fn engine_mirrors_worlds() {
    let mut config = ComfortConfig::default();
    (
        config.world.default_width_chunks,
        config.world.default_height_chunks,
    ) = (8, 4);
    let mut engine = ComfortEngine::new(config).unwrap();
    let state = engine.state_mut();
    let size = (8 * state.config_chunk(), 4 * state.config_chunk());
    assert!(size.0 >= 100 && size.1 >= 60, "{size:?}");
    let mut w = WorldGenerator::new()
        .world("REEF")
        .seed(4)
        .enable_all()
        .generate()
        .unwrap()
        .world;
    comfort_world::publish(&w, state).unwrap();
    let mut e = Editor::new(Authority::Server, 1000);
    let change = e
        .draw(
            &mut w,
            Shape::circle(TilePos::new(20, 9), 3, true),
            Tile::solid(kelp_server::base::TileId(10)),
            &Mask::default(),
            0,
        )
        .unwrap();
    comfort_world::publish_change(&change, state).unwrap();
    let live = &state.worlds[w.id()];
    for (p, t) in w.grid().iter() {
        let cell = live.get_tile(p.x as u32, p.y as u32).unwrap();
        assert_eq!(
            (cell.fg_raw, cell.bg_raw, cell.is_solid()),
            (u32::from(t.fg.0), t.bg.0, t.is_solid())
        );
    }
    assert!(live.get_tile(size.0 - 1, 5).unwrap().is_solid());
    // A player can spawn where the generator says it is safe.
    let s = w.spawn();
    state
        .spawn_player(
            testing::session(1),
            w.id().clone(),
            s.x as f32 + 0.1,
            s.y as f32 - 0.8,
        )
        .unwrap();
    let big = WorldGenerator::new()
        .world("BIG")
        .dimensions(500, 300)
        .generate()
        .unwrap()
        .world;
    assert!(comfort_world::publish(&big, state).is_err());
    assert!(!state.worlds.contains_key(big.id()));
}

trait Chunk {
    fn config_chunk(&mut self) -> u32;
}
impl Chunk for EngineState {
    fn config_chunk(&mut self) -> u32 {
        let probe = WorldId::parse("PROBE").unwrap();
        let size = u32::from(self.try_ensure_world(probe.clone()).unwrap().chunk_size);
        self.worlds.remove(&probe);
        size
    }
}

#[tokio::test]
async fn content_comes_from_a_mock_nemo() {
    let assets = kelp_server::effects::AssetManifest::default();
    let mut nemo = MockNemo::new(&testing::items(), &assets).unwrap();
    let content = Content::load(&nemo).await.unwrap();
    assert_eq!(content.items.version(), testing::items().version());
    nemo.issue(
        "t1",
        Identity {
            account: account(1),
            name: "Kai".into(),
        },
    );
    assert_eq!(nemo.redeem("t1").await.unwrap().name, "Kai");
    assert!(nemo.redeem("t1").await.is_err());
    nemo.version = 7;
    assert!(
        Content::load(&nemo).await.is_err(),
        "manifest of another version"
    );
    nemo.version = 0;
    nemo.items.truncate(100);
    assert!(Content::load(&nemo).await.is_err());
    nemo.health = ServiceHealth::Maintenance("Back soon".into());
    nemo.issue(
        "t2",
        Identity {
            account: account(1),
            name: "Kai".into(),
        },
    );
    assert!(nemo.redeem("t2").await.is_err());
}

/// Digs or places dirt in one commit that covers the bag and the tile.
async fn exchange(
    repo: &Repository<'_>,
    e: &mut Economy,
    w: &mut World,
    bag: ContainerId,
    x: i32,
    dig: bool,
) -> ComfortResult<()> {
    let catalog = testing::items();
    let p = TilePos::new(x, 5);
    let mut items = e.containers().begin();
    let mut tx = w.begin(1);
    if dig {
        items.add(e.containers(), &catalog, bag, ItemStack::new(item(2), 1))?;
        tx.set(w, p, Tile::AIR)?;
    } else {
        items.remove(e.containers(), bag, item(2), 1)?;
        tx.set(w, p, Tile::solid(TileId(2)))?;
    }
    let edit = w.stage(&tx, Authority::Server)?;
    let prepared = e.prepare_terrain(items, edit.clone())?;
    repo.commit(e, prepared).await?;
    assert!(w.apply_edit(&edit)?);
    assert!(!w.apply_edit(&edit)?, "repeating an edit changes nothing");
    Ok(())
}

#[tokio::test]
async fn bags_and_tiles_agree_after_a_crash_at_every_log_position() {
    const WIDTH: u64 = 12;
    let wal = Wal::new("terrain");
    let catalog = testing::items();
    let id = WorldId::parse("DIG").unwrap();
    let dirt = |w: &World| w.grid().tiles().iter().filter(|t| t.fg.0 == 2).count() as u64;
    let mut commits = Vec::new();
    {
        let store = wal.open();
        let repo = Repository::new(&store);
        let mut e = Economy::new(testing::currencies());
        let (bag, p) = e.prepare_container(chest(1)).unwrap();
        repo.commit(&mut e, p).await.unwrap();
        let mut w = World::new(id.clone(), Dimensions::new(32, 32).unwrap());
        let mut tx = w.begin(100);
        for x in 0..WIDTH as i32 {
            tx.set(&w, TilePos::new(x, 5), Tile::solid(TileId(2)))
                .unwrap();
        }
        w.commit(tx, Authority::Server).unwrap();
        let version = repo.save_world(&w, Version::NEW).await.unwrap();
        w.mark_saved();
        commits.push((e.revision(), w.revision()));
        for (i, (x, dig)) in [
            (0, true),
            (1, true),
            (0, false),
            (3, true),
            (4, true),
            (5, true),
        ]
        .into_iter()
        .enumerate()
        {
            exchange(&repo, &mut e, &mut w, bag, x, dig).await.unwrap();
            commits.push((e.revision(), w.revision()));
            match i {
                1 => repo.save_world_delta(&w).await.unwrap(),
                2 => {
                    // The journal is the only record of the latest edit.
                    repo.snapshot_economy(&e).await.unwrap();
                    assert!(repo.trim_journal(100).await.is_err());
                }
                4 => {
                    repo.save_world(&w, version).await.unwrap();
                    w.mark_saved();
                    repo.checkpoint(&e).await.unwrap();
                    assert_eq!(repo.trim_journal(100).await.unwrap(), 0);
                }
                _ => {}
            }
        }
        // Refused edits leave no trace: nothing to place, then no change.
        assert!(exchange(&repo, &mut e, &mut w, bag, 0, false)
            .await
            .is_err());
        assert_eq!(
            repo.list_worlds(10).await.unwrap(),
            std::slice::from_ref(&id)
        );
    }
    let log = std::fs::read(wal.file()).unwrap();
    let ends: Vec<_> = (0..log.len()).filter(|i| log[*i] == b'\n').collect();
    let cut = Wal::new("terrain-cut");
    let (mut last, mut seen) = (0, 0);
    for end in ends {
        for extra in [1, 8] {
            std::fs::write(cut.file(), &log[..(end + extra).min(log.len())]).unwrap();
            let store = cut.open();
            let repo = Repository::new(&store);
            let recovered = repo.recover(testing::currencies(), &catalog).await.unwrap();
            let Some((mut w, _)) = repo.load_world(&id).await.unwrap() else {
                continue;
            };
            recovered.replay(&mut w).unwrap();
            let e = &recovered.economy;
            assert_eq!(dirt(&w) + e.issued_items(item(2)), WIDTH);
            let state = (e.revision(), w.revision());
            assert!(commits.contains(&state), "{state:?}");
            assert!(e.revision() >= last, "went back in time");
            last = e.revision();
            seen += 1;
        }
    }
    assert!(seen > 20);
    assert_eq!(last, commits.last().unwrap().0);
}

/// Every kind of state a world can hold, saved whole and as a delta.
#[tokio::test]
async fn all_world_state_is_restored_exactly() {
    use kelp_server::permissions::{Access, AccessList};
    let wal = Wal::new("state");
    let id = WorldId::parse("STATE").unwrap();
    let chest = ContainerId::new(7).unwrap();
    let fill = |w: &mut World, x: i32| {
        let mut tx = w.begin(8);
        let p = |dy| TilePos::new(x, 10 + dy);
        let liquid = Tile::AIR.with_bg(TileId(14)).with_liquid(Liquid::Lava(9));
        let worn = Tile::solid(TileId(10))
            .with_bg(TileId(14))
            .with_damage(3)
            .with_flag(TileFlags::PROTECTED);
        tx.set(w, p(0), liquid).unwrap();
        tx.set(w, p(1), worn).unwrap();
        for (dy, detail) in [
            (
                2,
                TileDetail {
                    container: Some(chest),
                    owner: Some(account(1)),
                    ..Default::default()
                },
            ),
            (
                3,
                TileDetail {
                    planted: Some((item(1103), 123_456)),
                    ..Default::default()
                },
            ),
            (
                4,
                TileDetail {
                    label: Some("Müll | `4".into()),
                    data: [("mode".to_owned(), "open".to_owned())].into(),
                    ..Default::default()
                },
            ),
        ] {
            tx.set(w, p(dy), Tile::decor(TileId(1012))).unwrap();
            tx.set_detail(w, p(dy), Some(detail)).unwrap();
        }
        w.commit(tx, Authority::Server).unwrap();
    };
    let mut w = WorldGenerator::new()
        .world("STATE")
        .seed(9)
        .enable_all()
        .generate()
        .unwrap()
        .world;
    fill(&mut w, 3);
    w.claim(account(1)).unwrap();
    {
        let store = wal.open();
        let repo = Repository::new(&store);
        repo.save_world(&w, Version::NEW).await.unwrap();
        w.mark_saved();
        // Everything below reaches storage only through a delta.
        fill(&mut w, 90);
        w.update_access(|a| a.set(account(1), account(2), Access::Build))
            .unwrap();
        w.update_settings(WorldSettings {
            max_players: 12,
            gravity_percent: 80,
            weather: Some(testing::def("rain")),
            music: Some("tide".into()),
            listed: false,
        })
        .unwrap();
        w.set_spawn(TilePos::new(40, 12)).unwrap();
        w.set_region(
            testing::def("garden"),
            WorldRegion {
                rect: TileRect::new(TilePos::new(1, 1), 5, 5),
                access: AccessList::owned_by(account(3)),
            },
        )
        .unwrap();
        w.category = WorldCategory::Event;
        repo.save_world_delta(&w).await.unwrap();
    }
    let store = wal.open();
    let (loaded, _) = Repository::new(&store)
        .load_world(&id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded, w);
    assert_eq!(loaded.to_snapshot().unwrap(), w.to_snapshot().unwrap());
    let ripening = loaded.detail(TilePos::new(90, 13)).unwrap().planted;
    assert_eq!(ripening, Some((item(1103), 123_456)));
}

fn field<'a>(
    world: &'a World,
    economy: &'a Economy,
    catalog: &'a kelp_server::items::ItemCatalog,
    bag: ContainerId,
    now: u64,
) -> Field<'a> {
    Field {
        world,
        economy,
        catalog,
        bag,
        now,
        account: account(1),
        at: TilePos::new(5, 9),
    }
}

/// R04: planting and harvesting, killed at every position of the log.
#[tokio::test]
async fn a_seed_a_plant_and_its_harvest_are_never_lost_or_doubled() {
    let wal = Wal::new("farm");
    let catalog = testing::items();
    let (seed, wrap) = (item(testing::KELP_SEED), item(testing::KELP_WRAP));
    let id = WorldId::parse("FARM").unwrap();
    let at = TilePos::new(5, 9);
    let loot = LootTableBuilder::new("kelp-harvest")
        .item(1, wrap, 1, 200)
        .build()
        .unwrap();
    {
        let store = wal.open();
        let repo = Repository::new(&store);
        let mut e = Economy::new(testing::currencies());
        let (bag, p) = e.prepare_container(chest(1)).unwrap();
        repo.commit(&mut e, p).await.unwrap();
        let mut w = World::new(id.clone(), Dimensions::new(32, 32).unwrap());
        w.claim(account(1)).unwrap();
        let mut tx = w.begin(1);
        tx.set(&w, TilePos::new(5, 10), Tile::solid(TileId(2)))
            .unwrap();
        w.commit(tx, Authority::Server).unwrap();
        repo.save_world(&w, Version::NEW).await.unwrap();
        w.mark_saved();
        let gift = TransactionBuilder::new("seed", "test").unwrap();
        let gift = gift.reward(account(1), bag, &Bundle::default().item(seed, 1));
        let p = e.prepare(&catalog, gift, 0).unwrap();
        repo.commit(&mut e, p).await.unwrap();
        let work = field(&w, &e, &catalog, bag, 1000).plant(seed).unwrap();
        repo.commit(&mut e, work.prepared).await.unwrap();
        w.apply_edit(&work.edit).unwrap();
        repo.save_world_delta(&w).await.unwrap();
        let ripe = |w: &World, e: &Economy| {
            field(w, e, &catalog, bag, 9_000_000).harvest(|_| Ok(&loot), Seed(1))
        };
        let (_, dropped) = ripe(&w, &e).unwrap();
        let (work, taken) = ripe(&w, &e).unwrap();
        assert_eq!(dropped, taken, "trying again draws the same");
        repo.commit(&mut e, work.prepared).await.unwrap();
        // The process may also die before the world hears of it.
        w.apply_edit(&work.edit).unwrap();
        assert!(ripe(&w, &e).is_err());
    }
    let log = std::fs::read(wal.file()).unwrap();
    let cut = Wal::new("farm-cut");
    let (mut seen, mut bad) = (Vec::new(), Vec::new());
    for end in (0..log.len()).filter(|i| log[*i] == b'\n') {
        std::fs::write(cut.file(), &log[..=end]).unwrap();
        let store = cut.open();
        let repo = Repository::new(&store);
        let recovered = repo.recover(testing::currencies(), &catalog).await.unwrap();
        let Some((mut w, _)) = repo.load_world(&id).await.unwrap() else {
            continue;
        };
        recovered.replay(&mut w).unwrap();
        let e = &recovered.economy;
        let plant = u64::from(w.detail(at).is_some_and(|d| d.planted.is_some()));
        let fruit = u64::from(e.issued_items(wrap) > 0);
        let state = (e.issued_items(seed), plant, fruit);
        if ![(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1)].contains(&state)
            || (state == (0, 0, 0) && seen.contains(&(1, 0, 0)))
        {
            bad.push(state);
        }
        seen.push(state);
    }
    assert!(
        bad.is_empty(),
        "seeds, plants, fruit after a crash: {bad:?}"
    );
    seen.dedup();
    assert_eq!(seen, [(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1)]);
}
