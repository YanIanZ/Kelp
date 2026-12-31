use super::*;

/// A map of letters, with two letters for each tile. The second one is `<` for what looks to
/// the left and `*` for what is on.
fn map(rows: &[&str]) -> BTreeMap<Spot, Pipework> {
    let role = |c| {
        Some(match c {
            't' => Tube,
            'l' => Level,
            'u' => Upright,
            'c' => Crank,
            'x' => Crossover,
            'f' => Funnel,
            'v' => Valve,
            '?' => Scrambler,
            'o' => Collector,
            'L' => Lamp,
            's' => Spikes,
            'D' => Door,
            'S' => Stomper,
            'R' => Revolver,
            'V' => Vent,
            _ => return None,
        })
    };
    let mut out = BTreeMap::new();
    for (y, row) in rows.iter().enumerate() {
        for (x, two) in row.as_bytes().chunks(2).enumerate() {
            if let Some(role) = role(char::from(two[0])) {
                let (left, on) = (two[1] == b'<', two[1] == b'*');
                let steam = Steam {
                    on,
                    ..Steam::new(role)
                };
                out.insert((x as u32, y as u32), Pipework { left, steam });
            }
        }
    }
    out
}
fn run(map: &mut BTreeMap<Spot, Pipework>, start: Spot, way: Dir, now: u64) -> Vec<Spot> {
    let see = |spot| map.get(&spot).copied();
    let changed = burst((start, way), now, see, |_| false, &mut |_| 0);
    let spots = changed.keys().copied().collect();
    map.extend(changed);
    spots
}

#[test]
fn steam_goes_straight_then_right_then_left_and_only_where_it_may() {
    let on = |rows: &[&str], start, way| run(&mut map(rows), start, way, 1_000);
    // Straight on, although there are doors to both sides.
    assert_eq!(on(&["S ", "t ", "D "], (0, 0), Down), [(0, 2)]);
    assert_eq!(on(&["  S ", "D t D ", "  D "], (1, 0), Down), [(1, 2)]);
    // Down turns right to the left side of the map.
    assert_eq!(on(&["  S ", "D t D "], (1, 0), Down), [(0, 1)]);
    assert_eq!(on(&["  S ", "  t D "], (1, 0), Down), [(2, 1)]);
    // Pipes that lead one way only.
    assert_eq!(on(&["  S ", "  t l D "], (1, 0), Down), [(3, 1)]);
    assert!(on(&["  S ", "  t u D "], (1, 0), Down).is_empty());
    assert!(on(&["  S ", "  t c*D "], (1, 0), Down).is_empty());
    assert_eq!(on(&["  S ", "  t c D "], (1, 0), Down), [(3, 1)]);
    // A funnel does not take steam where it lets it out.
    assert_eq!(on(&["  S ", "  f D "], (1, 0), Down), [(2, 1)]);
    assert_eq!(on(&["  S ", "D f<D "], (1, 0), Down), [(0, 1)]);
    assert!(on(&["  S ", "  t f<D "], (1, 0), Down) != [(3, 1)]);
    // Two ways that do not meet: from above to the right, from the left down.
    assert_eq!(on(&["  S ", "D x D ", "  D "], (1, 0), Down), [(2, 1)]);
    assert_eq!(on(&["S ", "t x D ", "  D "], (0, 0), Down), [(1, 2)]);
    assert_eq!(on(&["  S ", "D x<D ", "  D "], (1, 0), Down), [(0, 1)]);
    // Lamps and spikes take it from below only, and a source from nowhere.
    assert_eq!(on(&["L ", "R "], (0, 1), Up), [(0, 0)]);
    assert!(on(&["S ", "L "], (0, 0), Down).is_empty());
    assert!(on(&["S ", "S ", "D "], (0, 0), Down).is_empty());
}

#[test]
fn a_valve_a_collector_and_a_door_remember() {
    let mut m = map(&["  S ", "D v D "]);
    for side in [2, 0, 2] {
        assert_eq!(
            run(&mut m, (1, 0), Down, 1),
            [(side.min(1), 1), (side.max(1), 1)]
        );
    }
    assert!(m[&(0, 1)].steam.on && !m[&(2, 1)].steam.on);
    // Three ways on, so the third stream sets all of them off.
    let rows = &["  S ", "D o D ", "  D "];
    let (mut m, all) = (map(rows), [(0, 1), (1, 1), (1, 2), (2, 1)]);
    for (now, n) in [(1, 1), (2, 1), (3, 4)] {
        assert_eq!(
            run(&mut m, (1, 0), Down, now),
            all[..]
                .iter()
                .copied()
                .filter(|s| n == 4 || *s == (1, 1))
                .collect::<Vec<_>>()
        );
    }
    // What it has is gone after a while.
    let mut m = map(rows);
    for now in [1, 2, 2 + KEEPS + 1, 3 + KEEPS + 1] {
        assert_eq!(run(&mut m, (1, 0), Down, now), [(1, 1)]);
    }
}

#[test]
fn a_circle_ends_and_no_burst_does_more_than_it_may() {
    // Steam that comes back to where it was.
    let ring = map(&["S ", "t t ", "t t "]);
    let see = |spot| ring.get(&spot).copied();
    let looks = std::cell::Cell::new(0);
    let count = |spot| {
        looks.set(looks.get() + 1);
        see(spot)
    };
    assert!(burst(((0, 0), Down), 1, count, |_| false, &mut |_| 0).is_empty());
    assert!(looks.get() < 100, "{} looks", looks.get());
    // A tube of any length ends after so many blocks.
    let long = |(x, y): Spot| {
        let role = if x == 0 && y > 0 { Vent } else { return None };
        let steam = Steam::new(role);
        Some(Pipework { left: false, steam })
    };
    let lit = burst(((0, 0), Down), 1, long, |_| false, &mut |_| 0);
    assert_eq!(lit.len(), REACH);
    // Collectors that are ready everywhere cannot make more work than allowed.
    let ready = |_| {
        let steam = Steam {
            charge: 3,
            since: 1,
            ..Steam::new(Collector)
        };
        Some(Pipework { left: false, steam })
    };
    let looks = std::cell::Cell::new(0);
    let count = |spot: Spot| {
        looks.set(looks.get() + 1);
        ready(spot)
    };
    let all = burst(((99, 99), Down), 1, count, |_| false, &mut |_| 0);
    assert!(
        all.len() <= WORK && looks.get() < 20 * WORK,
        "{} looks",
        looks.get()
    );
}

#[test]
fn lights_go_out_by_the_clock_and_nobody_is_shut_in() {
    let mut m = map(&["L ", "R "]);
    run(&mut m, (0, 1), Up, 1_000);
    let lamp = m[&(0, 0)].steam;
    assert!(lamp.is_on(1_000) && lamp.is_on(10_999) && !lamp.is_on(11_000));
    assert!(
        !lamp.is_on(0),
        "a clock that was set back by more than it lasts"
    );
    assert_eq!(lamp.turned(), None);
    let door = Steam::new(Door);
    assert!(door.turned().unwrap().on && !door.turned().unwrap().turned().unwrap().on);
    // Somebody is in the way of a door that closes and of spikes that come up.
    let held = |rows: &[&str], start, way| {
        let m = map(rows);
        burst(
            (start, way),
            1,
            |s| m.get(&s).copied(),
            |_| true,
            &mut |_| 0,
        )
        .len()
    };
    assert_eq!(held(&["S ", "D*"], (0, 0), Down), 0);
    assert_eq!(held(&["S ", "D "], (0, 0), Down), 1);
    assert_eq!(held(&["s ", "R "], (0, 1), Up), 0);
    assert_eq!(held(&["s*", "R "], (0, 1), Up), 1);
    // What an older build stored, or somebody else wrote.
    let bare: Steam = serde_json::from_str(r#"{"role":"lamp"}"#).unwrap();
    assert_eq!(bare, Steam::new(Lamp));
}

#[test]
fn a_block_rests_and_one_step_takes_only_so_many() {
    let mut boiler = Boiler::default();
    let world = WorldId::parse("STEAMY").unwrap();
    let who = AccountId::new(1).unwrap();
    let mut on = |x, now| {
        boiler.note((world.clone(), (x, 1)), who, now);
        boiler.waiting.len()
    };
    assert_eq!([on(1, 1_000), on(1, 1_299), on(1, 1_300)], [1, 1, 2]);
    // The clock was set back by an hour.
    assert_eq!(on(1, 0), 3);
    assert_eq!((2..20).map(|x| on(x, 5)).max(), Some(BURSTS));
}
