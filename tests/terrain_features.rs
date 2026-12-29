//! Optional generation features, surveys and compound editing tools.
use kelp_server::base::*;
use kelp_server::testing;
use kelp_server::worlds::{editing::*, generation::*, navigation, survey::*, *};

fn at(x: i32, y: i32) -> TilePos {
    TilePos::new(x, y)
}
fn config(preset: TerrainPreset, size: (u16, u16)) -> GenerationConfig {
    let mut c = GenerationConfig::preset(preset, Dimensions::new(size.0, size.1).unwrap());
    c.features = testing::features();
    c
}
fn made(c: &GenerationConfig, seed: u64) -> Generated {
    WorldGenerator::new()
        .seed(seed)
        .config(c.clone())
        .generate()
        .unwrap()
}
/// Centers of all dungeon rooms, as the report names them.
fn rooms(g: &Generated) -> Vec<TilePos> {
    let parse = |n: &String| {
        let (x, y) = n.strip_prefix("dungeon room ")?.split_once(',')?;
        Some(at(x.parse().ok()?, y.parse().ok()?))
    };
    g.report.notes.iter().filter_map(parse).collect()
}

#[test]
fn features_keep_every_world_valid_and_reproducible() {
    std::thread::scope(|s| {
        for presets in TerrainPreset::ALL.chunks(4) {
            s.spawn(move || {
                for &preset in presets {
                    for size in [(100, 60), (60, 40), (24, 24), (200, 120)] {
                        for seed in 0..5 {
                            let mut c = config(preset, size);
                            c.structures = testing::structures();
                            let (a, b) = (made(&c, seed), made(&c, seed));
                            assert_eq!(a.world, b.world, "{preset:?} {size:?} {seed}");
                            if preset == TerrainPreset::FloatingIslands {
                                assert!(rooms(&a).is_empty(), "nothing to bury rooms in");
                            }
                        }
                    }
                }
            });
        }
    });
}

#[test]
fn an_empty_feature_set_changes_neither_worlds_nor_files() {
    let plain = GenerationConfig::preset(TerrainPreset::Varied, Dimensions::new(100, 60).unwrap());
    let json = serde_json::to_string(&plain).unwrap();
    assert!(!json.contains("features"));
    assert_eq!(
        serde_json::from_str::<GenerationConfig>(&json).unwrap(),
        plain
    );
    let full = config(TerrainPreset::Varied, (100, 60));
    let json = serde_json::to_string(&full).unwrap();
    assert_eq!(
        serde_json::from_str::<GenerationConfig>(&json).unwrap(),
        full
    );
}

#[test]
fn dungeon_rooms_are_connected_in_both_directions() {
    let mut connected = 0;
    for seed in 0..60 {
        let mut c = config(TerrainPreset::Grassland, (200, 120));
        c.features.sky_islands = None;
        let g = made(&c, seed);
        let rooms = rooms(&g);
        assert_eq!(rooms.len(), 4, "seed {seed}");
        for a in &rooms {
            for b in &rooms {
                let path = navigation::find_path(g.world.grid(), *a, *b, 20_000).unwrap();
                assert!(path.is_some(), "seed {seed}: {a:?} to {b:?}");
                connected += 1;
            }
        }
        let first = rooms[0];
        for room in rooms {
            assert_eq!(g.world.tile(room).unwrap().fg, TileId(1031));
        }
        // Sealed: no cave, lava or water leads into it.
        let inside = g
            .world
            .grid()
            .flood(g.world.spawn(), 24_000, |t| !t.is_solid())
            .unwrap();
        let dungeon = g
            .world
            .grid()
            .flood(first, 3_000, |t| !t.is_solid())
            .unwrap();
        assert!(!inside.contains(&first), "seed {seed}");
        for p in dungeon {
            assert_eq!(g.world.tile(p).unwrap().liquid(), Liquid::None);
        }
    }
    assert_eq!(connected, 60 * 16);
}

#[test]
fn islands_float_clear_and_the_entrance_stays_on_the_ground() {
    let mut islands = 0;
    for seed in 0..40 {
        let mut c = config(TerrainPreset::Grassland, (200, 120));
        c.features = FeatureConfig {
            sky_islands: c.features.sky_islands,
            ..FeatureConfig::default()
        };
        let with = made(&c, seed);
        c.features = FeatureConfig::default();
        let without = made(&c, seed);
        let changed = without.world.grid().diff(with.world.grid()).unwrap();
        let added: Vec<_> = changed.iter().filter(|(_, _, t)| t.is_solid()).collect();
        islands += usize::from(!added.is_empty());
        let ground = Survey::of(&without.world);
        assert_eq!(ground.reachable, Survey::of(&with.world).reachable);
        for (p, old, _) in added {
            assert!(!old.is_solid() && p.y >= 4);
            // Nothing solid within the promised clearance, except the island itself.
            let below = (1..=8).map(|dy| p.offset(0, dy));
            assert!(below.clone().all(|q| !without.world.grid().is_solid(q)));
        }
        assert_eq!(with.world.spawn(), without.world.spawn(), "seed {seed}");
    }
    assert!(islands > 35, "{islands}");
}

#[test]
fn strata_replace_rock_only_and_decor_touches_a_surface() {
    let mut c = config(TerrainPreset::Grassland, (200, 120));
    c.features.dungeon = None;
    c.features.sky_islands = None;
    let g = made(&c, 9);
    let mut plain = c.clone();
    plain.features = FeatureConfig::default();
    let base = made(&plain, 9);
    let (mut layers, mut decor) = (0, 0);
    for (p, old, new) in base.world.grid().diff(g.world.grid()).unwrap() {
        if new.fg == TileId(1005) {
            assert_eq!(old.fg, TileId(10), "{p:?}");
            assert_eq!((old.bg, old.flags), (new.bg, new.flags));
            layers += 1;
        } else {
            assert!(
                old.is_open() && !new.is_solid() && old.bg == new.bg,
                "{p:?}"
            );
            assert_eq!(old.liquid(), Liquid::None);
            let side = if new.fg == TileId(1016) { 1 } else { -1 };
            assert!(g.world.grid().is_solid(p.offset(0, side)), "{p:?}");
            decor += 1;
        }
    }
    assert!(layers > 300 && decor > 20, "{layers} {decor}");
}

#[test]
fn invalid_features_are_named() {
    type Edit = fn(&mut FeatureConfig);
    let edits: [(&str, Edit); 5] = [
        ("strata", |f| f.strata[0].rows = (50, 50)),
        ("strata", |f| f.strata[0].tile = TileId::AIR),
        ("dungeon", |f| f.dungeon.as_mut().unwrap().rooms = 0),
        ("sky_islands", |f| {
            f.sky_islands.as_mut().unwrap().width = (9, 8)
        }),
        ("cave_decor", |f| f.cave_decor[0].percent = 101),
    ];
    for (name, edit) in edits {
        let mut c = config(TerrainPreset::Grassland, (100, 60));
        edit(&mut c.features);
        let e = c.validate().unwrap_err().to_string();
        assert!(e.contains(name), "{e}");
    }
}

#[test]
fn surveys_measure_and_choose_seeds() {
    let mut w = World::new(
        WorldId::parse("ROOM").unwrap(),
        Dimensions::new(8, 6).unwrap(),
    );
    let mut e = Editor::new(Authority::Server, 100);
    let floor = Shape::Rectangle {
        rect: TileRect::new(at(0, 5), 8, 1),
        filled: true,
    };
    e.draw(&mut w, floor, Tile::solid(TileId(10)), &Mask::default(), 0)
        .unwrap();
    let wall = Shape::Line(at(4, 0), at(4, 4));
    e.draw(&mut w, wall, Tile::solid(TileId(8)), &Mask::default(), 0)
        .unwrap();
    w.set_spawn(at(1, 4)).unwrap();
    let s = Survey::of(&w);
    assert_eq!((s.tiles, s.solid, s.covered), (48, 13, 0));
    assert_eq!((s.footings, s.reachable, s.largest_opening), (7, 4, 20));
    assert_eq!((s.count(TileId(10)), s.count(TileId(99))), (8, 0));

    let c = GenerationConfig::preset(TerrainPreset::Grassland, Dimensions::new(100, 60).unwrap());
    let rich = |s: &Survey| s.count(TileId(1023)) >= 3;
    let (seed, g) = find_seed(&c, 100, 200, rich).unwrap();
    assert!(seed >= 100 && rich(&Survey::of(&g.world)));
    assert_eq!(g.world.origin().unwrap().0, Seed(seed));
    assert!(find_seed(&c, 0, 3, |_| false).is_err());
}

#[test]
fn new_shapes_cover_exactly_their_tiles() {
    let bounds = Dimensions::new(20, 20).unwrap().rect();
    let count = |s: Shape| s.tiles(bounds).count();
    let diamond = |radius, filled| Shape::Diamond {
        center: at(10, 10),
        radius,
        filled,
    };
    assert_eq!(
        [
            count(diamond(0, true)),
            count(diamond(2, true)),
            count(diamond(2, false))
        ],
        [1, 13, 8]
    );
    let stroke = |to, radius| Shape::Stroke {
        from: at(5, 5),
        to,
        radius,
    };
    assert_eq!(count(stroke(at(9, 5), 0)), 5);
    assert_eq!(count(stroke(at(9, 5), 1)), 5 * 3 + 2);
    assert_eq!(count(stroke(at(5, 5), 1)), 5, "a point becomes a dot");
    // Both orientations, and clipped far outside without unbounded work.
    let t = Shape::Triangle(at(2, 2), at(6, 2), at(2, 6));
    assert_eq!(count(t), 15);
    assert_eq!(count(Shape::Triangle(at(2, 6), at(6, 2), at(2, 2))), 15);
    let huge = Shape::Triangle(
        at(i32::MIN, i32::MIN),
        at(i32::MAX, i32::MIN),
        at(0, i32::MAX),
    );
    assert_eq!(count(huge), 400);
    assert_eq!(count(stroke(at(i32::MAX, 5), 0)), 15);
}

#[test]
fn patterns_do_not_depend_on_drawing_order() {
    let (a, b) = (Tile::solid(TileId(2)), Tile::solid(TileId(10)));
    let mix = Pattern::mix(Seed(4), [(3, a), (1, b)]).unwrap();
    let rect = TileRect::new(at(0, 0), 40, 40);
    let picks: Vec<_> = rect.iter().map(|p| mix.at(p)).collect();
    let share = picks.iter().filter(|t| **t == Some(b)).count();
    assert!((300..500).contains(&share), "{share}");
    assert_eq!(mix.at(at(7, 9)), picks[9 * 40 + 7]);
    let checker = Pattern::Checker(a, b);
    assert_eq!(checker.at(at(-1, 0)), checker.at(at(1, 0)));
    let stripes = Pattern::Stripes {
        tiles: vec![a, b],
        thickness: 2,
        vertical: true,
    };
    let row: Vec<_> = (-2..4).map(|x| stripes.at(at(x, 5)) == Some(a)).collect();
    assert_eq!(row, [false, false, true, true, false, false]);
    let none = Pattern::Stripes {
        tiles: vec![],
        thickness: 0,
        vertical: false,
    };
    assert_eq!(none.at(at(1, 1)), None);
    assert!(Pattern::mix(Seed(1), []).is_err());
}

#[test]
fn compound_edits_undo_completely() {
    let mut w = made(&config(TerrainPreset::Grassland, (100, 60)), 3).world;
    let original = w.clone();
    let mut e = Editor::new(Authority::Server, 6000);
    let all = w.dimensions().rect();
    let mut rng = Seed(1).rng();
    let steps = [
        e.scatter(&mut w, all, Tile::decor(TileId(1012)), 30, &mut rng, 0),
        e.smooth(&mut w, all, 1),
        e.repeat(
            &mut w,
            TileRect::new(at(3, 3), 5, 4),
            Direction::Right,
            50,
            2,
        ),
        e.paint(
            &mut w,
            Shape::circle(at(50, 30), 6, true),
            &Pattern::Checker(Tile::AIR, Tile::solid(TileId(8))),
            &Mask::default(),
            3,
        ),
    ];
    let changed = steps
        .into_iter()
        .filter(|s| !s.as_ref().unwrap().tiles.is_empty())
        .count();
    assert!(changed >= 3);
    for _ in 0..changed {
        e.undo(&mut w, 9).unwrap();
    }
    assert_eq!(w.grid(), original.grid());
    assert!(e.undo(&mut w, 9).is_err());
}

#[test]
fn moving_an_area_carries_chests_and_never_buries_one() {
    let mut w = World::new(
        WorldId::parse("MOVE").unwrap(),
        Dimensions::new(12, 12).unwrap(),
    );
    let chest = |n| TileDetail {
        container: ContainerId::new(n),
        ..TileDetail::default()
    };
    let mut tx = w.begin(10);
    for (p, n) in [(at(1, 1), 1), (at(9, 9), 2)] {
        tx.set(&w, p, Tile::decor(TileId(1031))).unwrap();
        tx.set_detail(&w, p, Some(chest(n))).unwrap();
    }
    w.commit(tx, Authority::Server).unwrap();
    let before = w.clone();
    let mut e = Editor::new(Authority::Server, 100);
    let area = TileRect::new(at(1, 1), 3, 3);
    // Source and target overlap.
    e.move_area(&mut w, area, at(2, 2), 0).unwrap();
    assert_eq!(w.detail(at(2, 2)), Some(&chest(1)));
    assert_eq!(
        (w.detail(at(1, 1)), w.tile(at(1, 1))),
        (None, Some(Tile::AIR))
    );
    assert_eq!(w.details().len(), 2);
    e.undo(&mut w, 1).unwrap();
    assert_eq!((w.grid(), w.details()), (before.grid(), before.details()));
    e.redo(&mut w, 2).unwrap();
    assert_eq!(w.detail(at(2, 2)), Some(&chest(1)));
    let saved = w.clone();
    let area = TileRect::new(at(2, 2), 3, 3);
    for bad in [at(8, 8), at(10, 1), at(-1, 0)] {
        assert!(e.move_area(&mut w, area, bad, 3).is_err());
    }
    assert_eq!(w, saved);
}

#[test]
fn stamps_survive_files_and_reject_forgeries() {
    let w = made(&config(TerrainPreset::Volcanic, (100, 60)), 5).world;
    let stamp = Stamp::copy(w.grid(), TileRect::new(at(20, 20), 40, 30))
        .unwrap()
        .without_air();
    let json = stamp.to_json().unwrap();
    assert_eq!(Stamp::from_json(&json).unwrap(), stamp);
    let text = String::from_utf8(
        Stamp::from_rows(&["##"], |_| Some(Tile::solid(TileId(2))))
            .unwrap()
            .to_json()
            .unwrap(),
    )
    .unwrap();
    for (from, to) in [
        ("[[2,0]]", "[[2,7]]"),
        ("[[2,0]]", "[[3,0]]"),
        ("[[2,0]]", "[[4294967295,0],[4294967295,0]]"),
        ("[2,1]", "[65535,65535]"),
        ("kelp-stamp", "kelp-world"),
    ] {
        assert!(text.contains(from), "{text}");
        assert!(Stamp::from_json(text.replace(from, to).as_bytes()).is_err());
    }
}
