//! Entities, physics, navigation, players, messages, effects, events.
use comfort::prelude::Aabb2D;
use kelp_server::base::*;
use kelp_server::effects::*;
use kelp_server::entities::*;
use kelp_server::events::*;
use kelp_server::messages::*;
use kelp_server::permissions::{Grant, Permissions};
use kelp_server::players::*;
use kelp_server::testing::{account, def, player, session};
use kelp_server::text::{Localization, Vars};
use kelp_server::worlds::generation::*;
use kelp_server::worlds::{navigation::*, *};

fn at(x: i32, y: i32) -> TilePos {
    TilePos::new(x, y)
}
/// Rows of `#` solid, `=` platform, `~` water, `!` hazard.
fn grid(rows: &[&str]) -> TileGrid {
    let mut g = TileGrid::new(Dimensions::new(rows[0].len() as u16, rows.len() as u16).unwrap());
    let stamp = Stamp::from_rows(rows, |c| {
        Some(match c {
            '#' => Tile::solid(TileId(10)),
            '=' => Tile::decor(TileId(9)).with_flag(TileFlags::PLATFORM),
            '~' => Tile::AIR.with_liquid(Liquid::Water(15)),
            '!' => Tile::solid(TileId(9)).with_flag(flags::HAZARD),
            _ => Tile::AIR,
        })
    });
    for (p, t) in stamp.unwrap().place(at(0, 0)) {
        g.set(p, t).unwrap();
    }
    g
}
fn body(x: f32, feet: f32) -> Aabb2D {
    Aabb2D::new(x, feet - 1.8, 0.8, 1.8).unwrap()
}
fn run(g: &TileGrid, b: &mut Aabb2D, input: MoveInput, ticks: u32) -> (Contact, Vec2) {
    let (config, mut v, mut c) = (PhysicsConfig::default(), Vec2::ZERO, Contact::default());
    for _ in 0..ticks {
        c = step(g, &config, b, &mut v, input, 0.05).unwrap();
    }
    (c, v)
}

#[test]
fn bodies_fall_walk_jump_and_stop() {
    let g = grid(&[
        "..........",
        "..........",
        "..........",
        "..........",
        "..........",
        "....==....",
        "..........",
        ".......#..",
        "##########",
    ]);
    let mut b = body(1.0, 3.0);
    let (c, _) = run(&g, &mut b, MoveInput::default(), 40);
    assert!(c.grounded && (b.y + b.height - 8.0).abs() < 1e-4, "{b:?}");
    let (c, v) = run(
        &g,
        &mut b,
        MoveInput {
            walk: 1.0,
            ..Default::default()
        },
        40,
    );
    assert!(
        c.wall && v.x == 0.0 && b.x + b.width <= 7.0 && b.x > 5.9,
        "{b:?}"
    );
    // Up through the platform, rest on it, then drop through.
    let mut b = body(4.5, 8.0);
    let mut v = Vec2::ZERO;
    let config = PhysicsConfig::default();
    let mut peak = 9.0f32;
    for i in 0..40 {
        step(
            &g,
            &config,
            &mut b,
            &mut v,
            MoveInput {
                jump: i == 0,
                ..Default::default()
            },
            0.05,
        )
        .unwrap();
        peak = peak.min(b.y + b.height);
    }
    assert!(
        peak < 5.0 && (b.y + b.height - 5.0).abs() < 1e-4,
        "peak {peak} {b:?}"
    );
    run(
        &g,
        &mut b,
        MoveInput {
            down: true,
            ..Default::default()
        },
        40,
    );
    assert!((b.y + b.height - 8.0).abs() < 1e-4);
    assert!(step(
        &g,
        &config,
        &mut b,
        &mut v,
        MoveInput {
            walk: f32::NAN,
            ..Default::default()
        },
        0.05
    )
    .is_err());
    assert!(step(&g, &config, &mut b, &mut v, MoveInput::default(), 5.0).is_err());
    let w = grid(&["...", "...", "~~~", "~~~", "~~~", "!!!"]);
    let mut b = body(1.0, 3.0);
    let (c, _) = run(&w, &mut b, MoveInput::default(), 200);
    assert!(c.in_liquid && c.hazard && c.grounded);
}

#[test]
fn fast_bodies_do_not_skip_thin_walls() {
    // The longest allowed step at full speed covers six tiles.
    let g = grid(&[
        "..........",
        "..........",
        "....#.....",
        "....#.....",
        "##########",
        "..........",
        "..........",
    ]);
    let config = PhysicsConfig::default();
    // Sweep the start, since a coarse step may hit the wall by luck. Farther
    // away than this, friction stops the body first.
    for i in 5..30 {
        let shift = i as f32 * 0.1;
        let (mut b, mut v) = (body(shift, 4.0), Vec2::new(24.0, 0.0));
        let c = step(&g, &config, &mut b, &mut v, MoveInput::default(), 0.25).unwrap();
        assert!(c.wall && b.x + b.width <= 4.0, "from {shift}: {b:?}");
        let (mut b, mut v) = (body(7.0, 1.9 + shift * 0.7), Vec2::new(0.0, 24.0));
        let c = step(&g, &config, &mut b, &mut v, MoveInput::default(), 0.25).unwrap();
        assert!(c.grounded && b.y + b.height <= 4.0, "from {shift}: {b:?}");
    }
}

#[test]
fn random_movement_never_enters_solids() {
    std::thread::scope(|s| {
        for seed in 0..6u64 {
            s.spawn(move || {
                let w = WorldGenerator::new()
                    .seed(seed)
                    .terrain(TerrainPreset::ALL[seed as usize * 2])
                    .enable_all()
                    .generate()
                    .unwrap()
                    .world;
                let mut rng = Seed(seed).rng();
                let spawn = w.spawn();
                let mut b = body(spawn.x as f32 + 0.1, spawn.y as f32 + 1.0);
                let mut v = Vec2::ZERO;
                for tick in 0..4000 {
                    let force = if rng.below(10) == 0 {
                        Vec2::new(rng.unit() * 800.0 - 400.0, rng.unit() * 800.0 - 400.0)
                    } else {
                        Vec2::ZERO
                    };
                    let input = MoveInput {
                        walk: rng.unit() * 2.0 - 1.0,
                        jump: rng.below(4) == 0,
                        down: rng.below(5) == 0,
                        force,
                    };
                    step(
                        w.grid(),
                        &PhysicsConfig::default(),
                        &mut b,
                        &mut v,
                        input,
                        0.05,
                    )
                    .unwrap();
                    let inner =
                        Aabb2D::new(b.x + 0.01, b.y + 0.01, b.width - 0.02, b.height - 0.02)
                            .unwrap();
                    use kelp_server::base::geometry::Bounds;
                    assert!(
                        inner.tiles().iter().all(|p| !w.grid().is_solid(p)),
                        "seed {seed} tick {tick} {b:?}"
                    );
                }
            });
        }
    });
}

#[test]
fn paths_sight_and_reach() {
    let g = grid(&[
        "..............",
        "..............",
        "..............",
        "......#.......",
        "......#.......",
        ".....##....!..",
        "....###....!..",
        "##############",
    ]);
    let path = find_path(&g, at(1, 6), at(9, 6), 1000).unwrap().unwrap();
    assert_eq!(
        (path[0], path[path.len() - 1], path.len()),
        (at(1, 6), at(9, 6), 9)
    );
    assert!(path.windows(2).all(|w| steps(&g, w[0]).any(|q| q == w[1])));
    assert_eq!(
        find_path(&g, at(1, 6), at(6, 6), 1000).unwrap(),
        None,
        "inside a wall"
    );
    assert!(find_path(&g, at(1, 6), at(9, 6), 2).is_err(), "limit");
    assert!(!standable(&g, at(11, 4)), "standing on a hazard");
    let eye = at(1, 6).center();
    assert_eq!(first_obstacle(&g, eye, at(9, 6).center()), Some(at(4, 6)));
    assert_eq!(first_obstacle(&g, eye, at(3, 1).center()), None);
    assert!(
        can_reach(&g, eye, at(4, 6), 3.5),
        "the first wall tile itself is reachable"
    );
    assert!(!can_reach(&g, eye, at(5, 6), 9.0) && !can_reach(&g, eye, at(3, 1), 3.0));
    // Surface tiles beside the player are visible although their centers are not.
    let floor = at(3, 7);
    assert!(first_obstacle(&g, eye, floor.center()).is_some() && can_reach(&g, eye, floor, 4.0));
    assert!(!can_reach(&g, eye, at(5, 7), 9.0), "covered from above");
    assert!(!can_reach(&g, Vec2::new(f32::NAN, 0.0), at(1, 6), 99.0));
}

#[test]
fn entity_handles_index_and_triggers() {
    let mut e: Entities<u32> = Entities::new(500);
    let new = |x: f32, y: f32, n| Entity {
        kind: def("crab"),
        owner: None,
        body: body(x, y),
        velocity: Vec2::ZERO,
        data: n,
    };
    let first = e.spawn(new(1.0, 5.0, 0)).unwrap();
    assert_eq!(e.remove(first).unwrap().data, 0);
    let second = e.spawn(new(1.0, 5.0, 1)).unwrap();
    assert!(
        e.get(first).is_none() && e.remove(first).is_none() && e.update(first, |_| ()).is_err()
    );
    assert!(e.update(second, |c| c.body.x = f32::NAN).is_err());
    assert_eq!(e.get(second).unwrap().body.x, 1.0);
    let mut rng = Seed(1).rng();
    let mut ids = vec![second];
    for n in 2..400 {
        ids.push(
            e.spawn(new(rng.unit() * 100.0, 2.0 + rng.unit() * 50.0, n))
                .unwrap(),
        );
    }
    for _ in 0..300 {
        let id = ids[rng.below(ids.len() as u64) as usize];
        let (x, y) = (rng.unit() * 100.0, rng.unit() * 50.0);
        e.update(id, |c| (c.body.x, c.body.y) = (x, y)).unwrap();
    }
    // The indexed query must agree with a full scan.
    use kelp_server::base::geometry::Bounds;
    for _ in 0..100 {
        let (center, radius) = (
            Vec2::new(rng.unit() * 100.0, rng.unit() * 50.0),
            rng.unit() * 8.0,
        );
        let mut slow: Vec<_> = e
            .iter()
            .filter(|(_, c)| c.body.center().distance(center) <= radius)
            .map(|(id, _)| id)
            .collect();
        let mut fast: Vec<_> = e
            .nearby(center, radius)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        slow.sort();
        fast.sort();
        assert_eq!(slow, fast);
    }
    let mut t: Triggers<PlayerId> = Triggers::default();
    t.add(def("dock"), TileRect::new(at(0, 0), 3, 3)).unwrap();
    t.add(def("boat"), TileRect::new(at(2, 0), 3, 3)).unwrap();
    let here = |x| TileRect::new(at(x, 1), 1, 2);
    assert_eq!(
        t.update(player(1), here(0)),
        [Crossing::Entered(def("dock"))]
    );
    assert_eq!(
        t.update(player(1), here(2)),
        [Crossing::Entered(def("boat"))]
    );
    assert_eq!(t.update(player(1), here(4)), [Crossing::Left(def("dock"))]);
    assert_eq!(
        (t.remove(&player(1)), t.remove(&player(1))),
        (vec![Crossing::Left(def("boat"))], vec![])
    );
}

fn record(n: u64, name: &str) -> PlayerSnapshot {
    PlayerSnapshot::new(
        account(n),
        name,
        ContainerId::new(2 * n).unwrap(),
        ContainerId::new(2 * n + 1).unwrap(),
        0,
    )
    .unwrap()
}

#[test]
fn players_reconnect_expire_and_save() {
    let mut m = PlayerManager::new(1000);
    let kai = m.connect(session(1), record(1, "Kai")).unwrap();
    assert!(m.connect(session(1), record(2, "Moa")).is_err());
    assert!(
        m.connect(session(2), record(1, "Kai")).is_err(),
        "account online"
    );
    assert!(
        m.connect(session(2), record(2, "kai")).is_err(),
        "name differs by case only"
    );
    let reef = WorldId::parse("REEF").unwrap();
    assert!(m.teleport(kai, Vec2::ZERO).is_err());
    m.relocate(
        kai,
        Some(Location {
            world: reef.clone(),
            position: Vec2::new(3.0, 4.0),
        }),
    )
    .unwrap();
    assert!(m.teleport(kai, Vec2::new(f32::INFINITY, 0.0)).is_err());
    assert_eq!(
        (
            m.state(kai).unwrap(),
            m.in_world(&reef).count(),
            m.by_name(" KAI ")
        ),
        (PlayerState::InWorld, 1, Some(kai))
    );
    let dirty = m.unsaved(kai).unwrap().unwrap();
    m.saved(kai, dirty).unwrap();
    assert!(m.unsaved(kai).unwrap().is_none());
    m.disconnect(session(1), 100).unwrap();
    assert!(m.by_session(session(1)).is_err());
    assert_eq!((m.recipients().count(), m.expire(1099).len()), (0, 0));
    // The live state wins over the record that was loaded for the new login.
    assert_eq!(m.connect(session(3), record(1, "Kai")).unwrap(), kai);
    assert_eq!(m.get(kai).unwrap().location().unwrap().world, reef);
    m.disconnect(session(3), 2000).unwrap();
    let gone = m.expire(3000);
    assert_eq!(
        gone[0].location.as_ref().unwrap().position,
        Vec2::new(3.0, 4.0)
    );
    assert_eq!(
        PlayerSnapshot::from_json(&gone[0].to_json().unwrap()).unwrap(),
        gone[0]
    );
    assert!(m.by_account(account(1)).is_none());
    m.connect(session(4), record(2, "Kai")).unwrap();
    assert!(PlayerSnapshot::new(
        account(1),
        "a|b\n",
        ContainerId::new(1).unwrap(),
        ContainerId::new(2).unwrap(),
        0
    )
    .is_err());
}

/// E01: shoes and a zone give the same speed. The shoes come off inside the zone.
#[test]
fn two_sources_of_one_effect_end_separately() {
    let mut r = EffectRegistry::default();
    let swift = EffectDefinition::new("swift", "Swift", EffectDuration::Permanent).unwrap();
    let swift = swift.modify(Stat::WalkSpeed, 20);
    r.register(swift.clone()).unwrap();
    let (shoes, zone) = (def("shoes"), def("zone"));
    let mut a = ActiveEffects::default();
    let speed = |a: &ActiveEffects, now| a.percent(&r, Stat::WalkSpeed, now);
    a.hold(&swift, shoes.clone(), 0);
    a.hold(&swift, zone.clone(), 0);
    assert_eq!(speed(&a, 1), 120, "the same effect does not add up");
    a.release(&shoes);
    assert_eq!(speed(&a, 1), 120, "the zone still gives it");
    a.release(&shoes);
    a.release(&zone);
    assert_eq!((speed(&a, 1), a.clone()), (100, ActiveEffects::default()));
    // A potion for a while and shoes. Neither ends the other.
    let short = EffectDefinition {
        duration: EffectDuration::Milliseconds(100),
        ..swift.clone()
    };
    a.apply(&short, 0).unwrap();
    a.hold(&swift, shoes.clone(), 0);
    assert_eq!((speed(&a, 99), a.remaining(&swift.id, 50)), (120, None));
    assert!(a.expire(100).is_empty());
    assert_eq!(speed(&a, 100), 120, "shoes after the potion");
    a.release(&shoes);
    assert_eq!(
        (speed(&a, 100), a.expire(100)),
        (100, vec![swift.id.clone()])
    );
    a.apply(&short, 200).unwrap();
    a.hold(&swift, shoes.clone(), 200);
    a.release(&shoes);
    assert_eq!(
        (speed(&a, 299), a.remaining(&swift.id, 250)),
        (120, Some(50))
    );
    // Snapshots of before have no sources, and are written the same without them.
    let old = r#"{"swift":{"level":2,"until":300}}"#;
    let read: ActiveEffects = serde_json::from_str(old).unwrap();
    assert_eq!(speed(&read, 299), 140);
    assert_eq!(serde_json::to_string(&read).unwrap(), old);
}

#[test]
fn progression_and_effects() {
    let mut p = Progression::default();
    assert_eq!((p.add(99), p.add(1), p.level, p.experience), (0, 1, 2, 0));
    assert_eq!((p.add(200 + 300 + 5), p.level, p.experience), (2, 4, 5));
    p.add(u64::MAX);
    assert_eq!(
        (p.level, p.experience, p.needed()),
        (Progression::MAX_LEVEL, 0, None)
    );

    let ms = EffectDuration::Milliseconds;
    let mut r = EffectRegistry::default();
    let new = |id, d| EffectDefinition::new(id, id, d).unwrap();
    r.register(
        new("swift", ms(100))
            .modify(Stat::WalkSpeed, 20)
            .stacking(Stacking::Intensify { max: 3 }),
    )
    .unwrap();
    r.register(
        new("rested", ms(100))
            .modify(Stat::ExperienceGain, 50)
            .stacking(Stacking::Extend { max_ms: 250 }),
    )
    .unwrap();
    r.register(
        new("anchor", EffectDuration::Permanent)
            .modify(Stat::WalkSpeed, -100)
            .stacking(Stacking::Reject),
    )
    .unwrap();
    assert!(r.register(new("bad", ms(0))).is_err());
    assert!(r
        .register(new("bad", EffectDuration::Permanent).stacking(Stacking::Extend { max_ms: 5 }))
        .is_err());
    let mut a = ActiveEffects::default();
    let apply = |a: &mut ActiveEffects, id, now| a.apply(r.get(&def(id)).unwrap(), now);
    for now in 0..5 {
        apply(&mut a, "swift", now).unwrap();
        apply(&mut a, "rested", now).unwrap();
    }
    assert_eq!(
        (
            a.percent(&r, Stat::WalkSpeed, 5),
            a.remaining(&def("rested"), 4)
        ),
        (160, Some(250))
    );
    apply(&mut a, "anchor", 5).unwrap();
    assert!(apply(&mut a, "anchor", 5).is_err());
    assert_eq!(a.percent(&r, Stat::WalkSpeed, 5), 60);
    assert_eq!(a.percent(&r, Stat::WalkSpeed, 104), 0, "never negative");
    assert_eq!(a.expire(104), [def("swift")]);
    let mut m = PlayerManager::new(0);
    let id = m.connect(session(1), record(1, "Kai")).unwrap();
    let kai = m.get_mut(id).unwrap();
    kai.effects_mut()
        .apply(r.get(&def("rested")).unwrap(), 0)
        .unwrap();
    assert_eq!(
        (
            kai.grant_experience(100, &r, 50).unwrap(),
            kai.data().progression.experience
        ),
        (1, 50)
    );
    assert_eq!(kai.grant_experience(100, &r, 100).unwrap(), 0);
}

#[test]
fn assets_and_cues_are_validated() {
    let doc = |path: &str, sha: &str| {
        format!(
            r#"{{"kind":"kelp-assets","version":1,"data":{{"content_version":1,"assets":{{"waves":{{"kind":"sound","path":"{path}","bytes":5,"sha256":"{sha}","license":"CC0-1.0"}}}}}}}}"#
        )
    };
    let sha = "0".repeat(64);
    let m = AssetManifest::from_json(doc("sea/waves.ogg", &sha).as_bytes()).unwrap();
    for path in ["../x", "/etc/x", "a//b", "a/../b", "", "a\\\\b", "a b"] {
        assert!(
            AssetManifest::from_json(doc(path, &sha).as_bytes()).is_err(),
            "{path}"
        );
    }
    assert!(AssetManifest::from_json(doc("a", "abc").as_bytes()).is_err());
    let cue = |s| Cue::Sound(s).validate(&m);
    assert!(cue(SoundCue::new("waves").volume(50).at(Vec2::ZERO)).is_ok());
    assert!(
        cue(SoundCue::new("waves").volume(101)).is_err() && cue(SoundCue::new("wind")).is_err()
    );
    assert!(
        Cue::Music(Some("waves".into())).validate(&m).is_err(),
        "wrong asset type"
    );
    let storm = WeatherDefinition::new("storm", "Storm")
        .unwrap()
        .cue(Cue::Sound(SoundCue::new("waves").looping()))
        .wind(5.0);
    assert!(storm.validate(&m, &EffectRegistry::default()).is_ok());
    assert!(storm
        .effect(def("wet"))
        .validate(&m, &EffectRegistry::default())
        .is_err());
}

#[test]
fn messages_reach_the_right_people_within_bounds() {
    let mut m = PlayerManager::new(1000);
    let reef = WorldId::parse("REEF").unwrap();
    for (n, name) in [(1, "Kai"), (2, "Moa"), (3, "Lani")] {
        let id = m.connect(session(n), record(n, name)).unwrap();
        if n < 3 {
            m.relocate(
                id,
                Some(Location {
                    world: reef.clone(),
                    position: Vec2::new(n as f32 * 10.0, 5.0),
                }),
            )
            .unwrap();
        }
    }
    m.get_mut(player(2)).unwrap().settings_mut().language = def("id");
    let mut perms = Permissions::default();
    perms
        .grant(None, account(3), Grant::allow("staff.chat").unwrap(), 0)
        .unwrap();
    let mut out = Outbox::new(3, 2, 1000).unwrap();
    let mut send = |a: Audience, msg: &Message, now| out.send(&a, msg, m.recipients(), &perms, now);
    let hi = Message::system("hi");
    let near = Audience::nearby(&reef, Vec2::new(10.0, 5.0), 3.0);
    let staff = Audience::permission(PermissionId::parse("staff.chat").unwrap());
    let queued = [
        send(Audience::All, &hi, 0).queued,
        send(Audience::world(&reef), &hi, 0).queued,
        send(near, &hi, 0).queued,
        send(staff, &hi, 0).queued,
        send(Audience::All.except([player(1), player(3)]), &hi, 0).queued,
        send(Audience::group([player(2), player(9)]), &hi, 0).dropped,
    ];
    assert_eq!(queued, [3, 2, 1, 1, 1, 1]);
    // A high priority message displaces a normal one. Equal ones are replaced.
    assert_eq!(
        send(
            Audience::Player(player(1)),
            &Message::error("full").dedupe("e"),
            0
        )
        .queued,
        1
    );
    assert_eq!(
        send(
            Audience::Player(player(1)),
            &Message::error("newer").dedupe("e"),
            0
        )
        .replaced,
        1
    );
    let chat = Message::chat(player(3), "aloha");
    let limited: Vec<_> = (0..3)
        .map(|_| send(Audience::Player(player(3)), &chat, 0).rate_limited)
        .collect();
    assert_eq!(limited, [false, false, true]);
    assert!(!send(Audience::Player(player(3)), &chat, 1000).rate_limited);

    let texts = |ms: Vec<Message>| {
        ms.into_iter()
            .map(|m| match m.content {
                Content::Text(t) => t.plain(),
                _ => "?".into(),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(texts(out.drain(player(1), 2, 0)), ["newer", "hi"]);
    assert_eq!(texts(out.drain(player(1), 9, 0)), ["hi"]);
    out.send(
        &Audience::Player(player(1)),
        &hi.clone().expires_at(5),
        m.recipients(),
        &perms,
        0,
    );
    assert!(out.drain(player(1), 9, 5).is_empty());

    let doc = |lang: &str, text: &str| {
        format!(
            r#"{{"kind":"kelp-translations","version":1,"data":{{"language":"{lang}","messages":{{"gift":"{text}"}}}}}}"#
        )
    };
    let mut l = Localization::new(doc("en", "{name} sent {count}").as_bytes()).unwrap();
    l.add(doc("id", "{name} mengirim {count}").as_bytes())
        .unwrap();
    let gift = Message::translated(
        MessageKind::Notification,
        "gift",
        Some(1500),
        Vars::new().with("name", "{count}"),
    );
    let shown: Vec<_> = m
        .recipients()
        .map(|r| gift.resolve(&r.language, &l).unwrap().plain())
        .collect();
    assert_eq!(
        shown,
        [
            "{count} sent 1,500",
            "{count} mengirim 1,500",
            "{count} sent 1,500"
        ]
    );
}

#[test]
fn events_are_ordered_isolated_and_bounded() {
    let mut bus: EventBus<Vec<String>> = EventBus::new(16);
    let joined = |n| DomainEvent::PlayerConnected { player: player(n) };
    bus.on(EventKind::PlayerConnected, 0, |log, _, _| {
        log.push("late".into());
        Ok(())
    });
    bus.on(EventKind::PlayerConnected, 5, |log, _, _| {
        log.push("early".into());
        Err(ComfortError::internal("broken handler"))
    });
    bus.once(EventKind::PlayerConnected, |log, _, out| {
        log.push("once".into());
        out.push(DomainEvent::PlayerDisconnected { player: player(9) });
        Ok(())
    });
    let all = bus.on(None, -1, |log, e, _| {
        log.push(format!("{:?}", e.kind()));
        Ok(())
    });
    bus.publish(joined(1)).unwrap();
    bus.publish(joined(2)).unwrap();
    let mut log = Vec::new();
    let d = bus.dispatch(&mut log, 2);
    assert_eq!((d.processed, d.errors, d.remaining), (2, 2, 1));
    assert_eq!(
        log,
        [
            "early",
            "late",
            "once",
            "PlayerConnected",
            "early",
            "late",
            "PlayerConnected"
        ]
    );
    bus.dispatch(&mut log, 9);
    assert_eq!(log.last().unwrap(), "PlayerDisconnected");
    assert_eq!(
        bus.trace().iter().map(|r| r.depth).collect::<Vec<_>>(),
        [0, 0, 1]
    );
    assert!(bus.unsubscribe(all) && !bus.unsubscribe(all));

    // A handler that republishes its own event stops at the recursion limit.
    let mut bus: EventBus<u32> = EventBus::new(16);
    bus.on(EventKind::WorldLoaded, 0, |n, e, out| {
        *n += 1;
        out.push(e.clone());
        Ok(())
    });
    let loaded = DomainEvent::WorldLoaded {
        world: WorldId::parse("REEF").unwrap(),
    };
    bus.publish(loaded.clone()).unwrap();
    let mut n = 0;
    assert_eq!((bus.dispatch(&mut n, 1000).errors, n), (1, 8));
    bus.guard(EventKind::WorldLoaded, |n, _| {
        if *n > 5 {
            Err(ComfortError::forbidden("closed"))
        } else {
            Ok(())
        }
    });
    assert!(bus.check(&3, &loaded).is_ok() && bus.check(&6, &loaded).is_err());
    assert!((0..16).all(|_| bus.publish(loaded.clone()).is_ok()) && bus.publish(loaded).is_err());
}

#[test]
fn schedule_orders_repeats_and_cancels() {
    let mut s = Schedule::new(4);
    s.at(20, "b").unwrap();
    s.at(10, "a").unwrap();
    let c = s.at(20, "c").unwrap();
    let r = s.every(0, 15, "r").unwrap();
    assert!(s.at(1, "full").is_err() && s.every(0, 0, "zero").is_err());
    let mut run = |now, budget| {
        s.run(now, budget)
            .into_iter()
            .map(|(_, t)| t)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (run(9, 9), run(20, 3), run(20, 9)),
        (vec![], vec!["a", "r", "b"], vec!["c"])
    );
    assert_eq!(
        (run(100, 9), run(104, 9), run(105, 9)),
        (vec!["r"], vec![], vec!["r"])
    );
    assert!(!s.cancel(c) && s.cancel(r) && s.is_empty());
}
