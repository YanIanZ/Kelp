use kelp_server::base::*;
use kelp_server::permissions::{Access, AccessList};
use kelp_server::testing;
use kelp_server::worlds::editing::*;
use kelp_server::worlds::generation::*;
use kelp_server::worlds::*;

fn at(x: i32, y: i32) -> TilePos {
    TilePos::new(x, y)
}
fn empty() -> World {
    World::new(
        WorldId::parse("TEST").unwrap(),
        Dimensions::new(40, 30).unwrap(),
    )
}
fn made(preset: TerrainPreset, seed: u64, size: (u16, u16)) -> Generated {
    let mut config = GenerationConfig::preset(preset, Dimensions::new(size.0, size.1).unwrap());
    config.structures = testing::structures();
    WorldGenerator::new()
        .seed(seed)
        .config(config)
        .generate()
        .unwrap_or_else(|e| panic!("{preset:?} {seed}: {e}"))
}

#[test]
fn tiles_are_compact_and_keep_comfort_flags() {
    assert_eq!(std::mem::size_of::<Tile>(), 8);
    let t = Tile::solid(TileId(7))
        .with_liquid(Liquid::Lava(99))
        .with_flag(TileFlags::PROTECTED);
    assert_eq!((t.liquid(), t.flags.0), (Liquid::Lava(15), 0b1001));
    assert!(t.is_hazard() && !t.without_flag(TileFlags::SOLID).is_solid());
}

#[test]
fn transactions_check_rights_when_committed() {
    let [owner, friend, stranger] = [1, 2, 3].map(testing::account);
    let mut w = empty();
    w.claim(owner).unwrap();
    assert!(w.claim(friend).is_err());
    w.update_access(|a| a.set(owner, friend, Access::Build))
        .unwrap();
    let plot = WorldRegion {
        rect: TileRect::new(at(0, 0), 5, 5),
        access: AccessList::owned_by(stranger),
    };
    w.set_region(testing::def("plot"), plot.clone()).unwrap();
    assert!(
        w.set_region(testing::def("other"), plot).is_err(),
        "overlap"
    );
    let brick = Tile::solid(TileId(10));
    let edit = |w: &mut World, who, p| {
        let mut tx = w.begin(10);
        tx.set(w, p, brick)?;
        w.commit(tx, Authority::Player(testing::account(who)))
    };
    assert!(edit(&mut w, 3, at(10, 10)).is_err());
    assert!(
        edit(&mut w, 2, at(1, 1)).is_err(),
        "world builder has no rights in the plot"
    );
    edit(&mut w, 3, at(1, 1)).unwrap();
    edit(&mut w, 1, at(2, 1)).unwrap();
    // Rights revoked between staging and commit.
    let mut tx = w.begin(10);
    tx.set(&w, at(9, 9), brick).unwrap();
    w.update_access(|a| a.set(owner, friend, Access::None))
        .unwrap();
    assert!(w.commit(tx, Authority::Player(friend)).is_err());
    assert!(edit(&mut w, 2, at(9, 9)).is_err());
    // One forbidden tile rejects the whole batch.
    let before = w.clone();
    let mut tx = w.begin(10);
    tx.set(&w, at(10, 10), brick).unwrap();
    tx.set(&w, at(11, 10), brick.with_flag(TileFlags::PROTECTED))
        .unwrap();
    let locked = w.commit(tx, Authority::Player(owner)).unwrap();
    assert_eq!(locked.tiles.len(), 2);
    let mut tx = w.begin(10);
    tx.set(&w, at(12, 10), brick).unwrap();
    tx.set(&w, at(11, 10), Tile::AIR).unwrap();
    let state = w.clone();
    assert!(w.commit(tx, Authority::Player(owner)).is_err());
    assert_eq!(w, state);
    assert_ne!(w, before);
    let mut tx = w.begin(1);
    tx.set(&w, at(0, 0), brick).unwrap();
    assert!(tx.set(&w, at(0, 1), brick).is_err() && tx.set(&w, at(99, 0), brick).is_err());
}

#[test]
fn snapshots_deltas_and_manager() {
    let mut w = made(TerrainPreset::Varied, 5, (100, 60)).world;
    let mut tx = w.begin(5);
    tx.set_detail(
        &w,
        at(3, 3),
        Some(TileDetail {
            label: Some("Dock".into()),
            planted: Some((testing::item(1103), 5)),
            ..Default::default()
        }),
    )
    .unwrap();
    w.commit(tx, Authority::Server).unwrap();
    let bytes = w.to_snapshot().unwrap();
    let base = World::from_snapshot(&bytes).unwrap();
    assert_eq!(base, w);
    assert!(bytes.len() < 6000 * 8 / 2, "{} bytes", bytes.len());
    // Any corruption is detected.
    for i in (0..bytes.len()).step_by(97) {
        let mut bad = bytes.clone();
        bad[i] ^= 0x20;
        assert!(World::from_snapshot(&bad).is_err(), "byte {i}");
        assert!(World::from_snapshot(&bytes[..i]).is_err());
    }
    let mut live = base.clone();
    live.mark_saved();
    let mut e = Editor::new(Authority::Server, 100);
    e.draw(
        &mut live,
        Shape::circle(at(50, 10), 3, true),
        Tile::solid(TileId(10)),
        &Mask::default(),
        0,
    )
    .unwrap();
    let delta = live.to_delta(base.revision()).unwrap();
    assert!(delta.len() < bytes.len() / 2);
    assert_eq!(base.with_delta(&delta).unwrap(), live);
    assert!(live.with_delta(&delta).is_err(), "delta needs its own base");
    assert!(World::from_snapshot(&delta).is_err());

    let mut m = WorldManager::new(1);
    let id = w.id().clone();
    m.load(&id, &bytes, 0).unwrap();
    assert!(m.load(&id, &bytes, 0).is_err() && m.create(empty(), 0).is_err());
    let r = m.get(&id).unwrap().revision();
    m.get_mut(&id, 10).unwrap().set_spawn(at(1, 1)).unwrap();
    assert_eq!(m.unsaved().count(), 1);
    assert!(m.unload(&id).is_err());
    m.saved(&id, r).unwrap();
    assert!(
        m.unload(&id).is_err(),
        "an older save does not cover newer changes"
    );
    m.saved(&id, r + 1).unwrap();
    assert_eq!((m.idle(19, 10).len(), m.idle(20, 10).len()), (0, 1));
    let copy = m
        .unload(&id)
        .unwrap()
        .duplicate(WorldId::parse("COPY").unwrap());
    assert_eq!(
        copy.detail(at(3, 3)).unwrap(),
        &TileDetail {
            label: Some("Dock".into()),
            ..Default::default()
        }
    );
}

#[test]
fn editing_shapes_stamps_undo_and_masks() {
    let mut w = empty();
    let mut e = Editor::new(Authority::Server, 1200);
    let (rock, turf) = (Tile::solid(TileId(10)), Tile::solid(TileId(1001)));
    let count = |w: &World| w.grid().tiles().iter().filter(|t| t.is_solid()).count();
    let mut draw = |w: &mut World, s| e.draw(w, s, rock, &Mask::default(), 0).unwrap().tiles.len();
    let rect = TileRect::new(at(2, 2), 6, 4);
    assert_eq!(
        draw(
            &mut w,
            Shape::Rectangle {
                rect,
                filled: false
            }
        ),
        16
    );
    assert_eq!(draw(&mut w, Shape::Line(at(10, 0), at(20, 5))), 11);
    assert_eq!(draw(&mut w, Shape::circle(at(30, 15), 2, true)), 21);
    // Mostly outside the world, and a line with extreme endpoints.
    assert_eq!(
        draw(
            &mut w,
            Shape::Rectangle {
                rect: TileRect::new(at(-5, 28), 7, u32::MAX),
                filled: true
            }
        ),
        4
    );
    draw(&mut w, Shape::Line(at(i32::MIN, 0), at(i32::MAX, 1)));
    let snapshot = w.clone();
    let flood = e.flood_fill(&mut w, at(4, 4), turf, 1).unwrap();
    assert_eq!(flood.tiles.len(), 8, "stays inside the outline");
    let room = Stamp::copy(w.grid(), rect).unwrap();
    assert_eq!(room.rotated().dimensions(), Dimensions::new(4, 6).unwrap());
    let four = room.rotated().rotated().rotated().rotated();
    assert!(four == room && room.mirrored().mirrored() == room && room.flipped().flipped() == room);
    e.paste(&mut w, &room, at(20, 20), 2).unwrap();
    let only_turf = |t: Tile| t.fg == TileId(1001);
    let mask = Mask {
        region: Some(TileRect::new(at(0, 0), 10, 10)),
        filter: Some(&only_turf),
    };
    let all = w.dimensions().rect();
    let preview = e
        .preview(&w, all.iter().map(|p| (p, Tile::AIR)), &mask)
        .unwrap();
    assert_eq!(preview.len(), 8);
    e.replace(&mut w, all, TileId(1001), Tile::AIR, 3).unwrap();
    let edited = w.clone();
    for _ in 0..3 {
        e.undo(&mut w, 4).unwrap();
    }
    assert_eq!(w.grid(), snapshot.grid());
    for _ in 0..3 {
        e.redo(&mut w, 5).unwrap();
    }
    assert!(w.grid() == edited.grid() && e.redo(&mut w, 5).is_err());
    // Someone else changed a tile: undo refuses and can be retried.
    let mut tx = w.begin(1);
    tx.set(&w, at(4, 4), rock).unwrap();
    w.commit(tx, Authority::Server).unwrap();
    let solid = count(&w);
    assert!(e.undo(&mut w, 6).is_err() && count(&w) == solid);
    assert!(
        Editor::new(Authority::Server, 10)
            .clear(&mut w, all, 0)
            .is_err(),
        "limit"
    );
    let mut guest = Editor::new(Authority::Player(testing::account(9)), 1200);
    assert!(guest.clear(&mut w, all, 0).is_err() && count(&w) == solid);
    assert!(e
        .audit()
        .iter()
        .any(|r| r.operation == "undo" && r.tiles > 0));
    e.restore_region(&mut w, &snapshot, all, 7).unwrap();
    assert_eq!(w.grid(), snapshot.grid());
}

#[test]
fn every_preset_is_valid_across_seeds_and_sizes() {
    let known = testing::items();
    std::thread::scope(|s| {
        for presets in TerrainPreset::ALL.chunks(4) {
            let known = &known;
            s.spawn(move || {
                for &preset in presets {
                    for (seed, size) in
                        (0..12).flat_map(|s| [(s, (50, 30)), (s, (100, 60)), (s, (24, 24))])
                    {
                        // Bedrock, spawn safety and tile consistency are checked by the generator.
                        let g = made(preset, seed, size);
                        let unknown = g
                            .world
                            .grid()
                            .tiles()
                            .iter()
                            .find(|t| !t.fg.is_air() && known.block(t.fg).is_none());
                        assert_eq!(unknown, None);
                        assert!(g
                            .world
                            .tile(g.world.spawn())
                            .unwrap()
                            .has(TileFlags::PROTECTED));
                    }
                }
            });
        }
    });
}

#[test]
fn generation_is_deterministic_and_configurable() {
    let a = made(TerrainPreset::Grassland, 1, (100, 60));
    assert_eq!(a.world, made(TerrainPreset::Grassland, 1, (100, 60)).world);
    assert_ne!(
        a.world.terrain_hash(),
        made(TerrainPreset::Grassland, 2, (100, 60))
            .world
            .terrain_hash()
    );
    // Frozen output: update together with GENERATOR_VERSION only.
    let frozen: Vec<_> = [
        TerrainPreset::Grassland,
        TerrainPreset::FloatingIslands,
        TerrainPreset::Varied,
    ]
    .map(|p| made(p, 12345, (100, 60)).report.terrain_hash)
    .into();
    assert_eq!(
        (GENERATOR_VERSION, frozen),
        (1, FROZEN.map(String::from).to_vec())
    );

    let plain = || WorldGenerator::new().seed(3).dimensions(200, 120);
    let count = |g: &Generated, f: &dyn Fn(Tile) -> bool| {
        g.world.grid().tiles().iter().filter(|t| f(**t)).count()
    };
    let bare = plain().generate().unwrap();
    let hollow = |t: Tile| !t.is_solid() && t.bg == TileId(14);
    let ore = |t: Tile| (1020..=1023).contains(&t.fg.0);
    assert_eq!((count(&bare, &hollow), count(&bare, &ore)), (0, 0));
    assert!(
        bare.world
            .grid()
            .tiles()
            .iter()
            .filter(|t| t.has(TileFlags::PROTECTED))
            .count()
            == 2
    );
    let full = plain().enable_all().generate().unwrap();
    let rock = count(&full, &|t| t.fg == TileId(10)) + count(&full, &ore);
    assert!(count(&full, &hollow) > 1000);
    assert!((1..=rock * 45 / 1000 + 1).contains(&count(&full, &ore)));

    let mut steps = Vec::new();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let stopped = plain().generate_with(&cancel, |n, total| {
        steps.push((n, total));
        cancel.store(n == 3, std::sync::atomic::Ordering::Relaxed);
    });
    assert!(stopped.is_err());
    assert_eq!(steps, [(1, 10), (2, 10), (3, 10)]);
    assert!(plain().dimensions(5, 5).generate().is_err());
}
const FROZEN: [&str; 3] = ["4afab0ef415b8f1a", "2e73739e09b8c9f2", "d9d17ef5b397a103"];

#[test]
fn preview_is_a_wellformed_png() {
    let w = made(TerrainPreset::Islands, 7, (50, 30)).world;
    let png = preview::png(&w, 2, &testing::color).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(png[16..24], [0, 0, 0, 100, 0, 0, 0, 60]);
    assert!(preview::png(&w, 5000, &testing::color).is_err());
}

#[test]
fn rivers_hold_their_water() {
    let mut total = 0;
    for seed in 0..40 {
        let mut config =
            GenerationConfig::preset(TerrainPreset::Grassland, Dimensions::new(200, 80).unwrap());
        let l = config.liquids.as_mut().unwrap();
        (l.ponds, l.lava_depth, l.rivers) = (0, 0, 2);
        let g = WorldGenerator::new()
            .seed(seed)
            .config(config)
            .generate()
            .unwrap();
        let tile = |p| g.world.tile(p).unwrap();
        let wet = |p| tile(p).liquid() != Liquid::None;
        for y in 0..80 {
            for x in 0..200 {
                let p = at(x, y);
                if !wet(p) {
                    continue;
                }
                total += 1;
                for side in [p.offset(-1, 0), p.offset(1, 0), p.offset(0, 1)] {
                    assert!(wet(side) || tile(side).is_solid(), "seed {seed} {side:?}");
                }
            }
        }
    }
    assert!(total > 1000, "{total}");
}
