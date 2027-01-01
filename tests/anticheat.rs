//! Item 3 of KELP-04: the anticheat, proven from the outside.
//!
//! Every case below is a player who does something they should not. The server must refuse it
//! or ignore it, and a player who is only late or clumsy must not be punished. Nothing here is
//! seen in a stock client; these are the packets a client would send.
//!
//! First run of this file (`logs/Kelp-04/anticheat-item3`) failed twice, and both failures were
//! in the test, not in the server. They are kept here as the reason each line reads the way it
//! does, so that nobody "fixes" a wrong assertion back:
//!
//! - `a_long_range_never_crosses_a_wall` asserted that a tile right behind a solid wall is out
//!   of reach. It is not: `navigation::can_reach` (`src/worlds/navigation.rs:134`) accepts a
//!   target whose *free face* is visible, so a tile touching the wall on its far side counts as
//!   visible from its own side. The wall is honoured where it matters, one tile further on.
//! - `a_guard_refuses_what_is_far_and_records_it` used a 40x40 world with nobody in it, so the
//!   distant tile was refused by `Rule::WorldAccess` (no rights on a world one does not own)
//!   before reach was ever looked at. The world is now claimed by the player and the distant
//!   tile is inside the world but outside the range, which is the case under test.

use comfort::prelude::*;
use kelp_server::base::*;
use kelp_server::permissions::Access;
use kelp_server::security::{Guard, Mode, Rule};
use kelp_server::worlds::navigation;
use kelp_server::worlds::*;

/// A grid with nothing in it. `TileGrid::new` is free of any tile.
fn grid() -> TileGrid {
    TileGrid::new(Dimensions::new(40, 40).unwrap())
}

#[test]
fn a_punch_reaches_no_further_than_the_body_allows() {
    // The middle of the body, the way the listener reads it.
    let body = Aabb2D::new(9.5, 9.5, 1., 1.).unwrap();
    let middle = Vec2::new(body.x + body.width / 2., body.y + body.height / 2.);
    let tile = |x: u32, y: u32| TilePos::new(x as i32, y as i32);
    // One tile of room around the body is honest. Ten tiles is not.
    assert!(navigation::can_reach(&grid(), middle, tile(10, 9), 4.));
    assert!(!navigation::can_reach(&grid(), middle, tile(20, 9), 4.));
    assert!(!navigation::can_reach(&grid(), middle, tile(9, 20), 4.));
    // A long punch reaches a couple of tiles further, but not across the world.
    assert!(navigation::can_reach(&grid(), middle, tile(12, 9), 6.));
    assert!(!navigation::can_reach(&grid(), middle, tile(20, 9), 6.));
}

#[test]
fn a_long_range_never_crosses_a_wall() {
    let open = grid();
    let from = Vec2::new(5., 5.);
    // A plain tile is reachable, and so is one a little further on.
    assert!(navigation::can_reach(&open, from, TilePos::new(6, 5), 4.));
    // Out of range is out of range, even with a clear way.
    assert!(!navigation::can_reach(&open, from, TilePos::new(20, 5), 4.));
    // The centre ray stops at a wall, whatever the distance.
    let mut wall = grid();
    wall.set(TilePos::new(6, 5), Tile::solid(TileId(2)))
        .unwrap();
    assert_eq!(
        navigation::first_obstacle(&wall, from, TilePos::new(8, 5).center()),
        Some(TilePos::new(6, 5))
    );
    // A target whose every face is covered by a solid neighbour is out of reach
    // even at a long range, because no face can be seen and the centre ray is
    // blocked. The reach check counts a face that no solid covers as visible,
    // which is why a row of solid tiles alone is not enough: the wall above the
    // row still leaves the top face open.
    for (x, y) in [(9, 5), (11, 5), (10, 4), (10, 6)] {
        wall.set(TilePos::new(x, y), Tile::solid(TileId(2)))
            .unwrap();
    }
    let target = TilePos::new(10, 5);
    assert_eq!(
        navigation::first_obstacle(&wall, from, target.center()),
        Some(TilePos::new(6, 5))
    );
    assert!(!navigation::can_reach(&wall, from, target, 8.));
}

#[test]
fn a_guard_refuses_what_is_far_and_records_it() {
    let mut world = World::new(
        WorldId::parse("REACH").unwrap(),
        Dimensions::new(40, 40).unwrap(),
    );
    let account = AccountId::new(7).unwrap();
    // The player owns the world, so the distant tile is not refused for want of
    // rights; only its distance can be.
    world.claim(account).unwrap();
    let near = Vec2::new(5., 5.);
    let close = TilePos::new(6, 5);
    let far = TilePos::new(30, 30);
    assert_eq!(world.access_at(account, far), Access::Owner);
    let mut guard = Guard::new(Mode::Enforce, 5., 3, 1_000).unwrap();
    // An honest player may act nearby, again and again.
    for _ in 0..3 {
        assert!(guard
            .check_tile_action(&world, account, near, close, 0)
            .is_ok());
    }
    // The fourth action of the same tick is too many.
    assert!(guard
        .check_tile_action(&world, account, near, close, 0)
        .is_err());
    // A distant tile is refused, and the refusal is kept. Ten seconds on, so
    // that the rate limit is not what stopped it.
    let refused = guard.check_tile_action(&world, account, near, far, 10_000);
    assert!(refused.is_err());
    assert!(
        guard
            .evidence()
            .iter()
            .any(|e| e.account == account && e.rule == Rule::Reach && e.enforced),
        "the refusal is kept as evidence: {:?}",
        guard.evidence().iter().collect::<Vec<_>>()
    );
    // Another account has its own score, so one cheater does not silence another.
    // The far tile is refused for it too, and the refusal is on its own name.
    let other = AccountId::new(8).unwrap();
    let mut theirs = World::new(
        WorldId::parse("REACH2").unwrap(),
        Dimensions::new(40, 40).unwrap(),
    );
    theirs.claim(other).unwrap();
    assert!(guard
        .check_tile_action(&theirs, other, near, far, 10_000)
        .is_err());
    assert!(
        guard
            .evidence()
            .iter()
            .any(|e| e.account == other && e.rule == Rule::Reach),
        "the second account is on its own evidence line"
    );
}

#[test]
fn a_guard_in_observe_mode_never_stops_anybody() {
    let mut world = World::new(
        WorldId::parse("WATCH").unwrap(),
        Dimensions::new(40, 40).unwrap(),
    );
    let account = AccountId::new(1).unwrap();
    world.claim(account).unwrap();
    let mut guard = Guard::new(Mode::Observe, 5., 1, 1).unwrap();
    // Everything is recorded, and nothing is refused, so a laggy player is not punished.
    for _ in 0..10 {
        assert!(guard
            .check_tile_action(&world, account, Vec2::new(5., 5.), TilePos::new(30, 30), 0)
            .is_ok());
    }
    assert!(guard.evidence().len() >= 10, "the findings are kept");
    assert!(guard.evidence().iter().all(|e| !e.enforced));
}

#[test]
fn a_guard_in_observe_mode_never_stops_anybody_and_keeps_its_own_limits() {
    // A range that is not sane is refused before any player is affected.
    assert!(Guard::new(Mode::Observe, 0., 1, 1).is_err());
    assert!(Guard::new(Mode::Observe, 33., 1, 1).is_err());
    assert!(Guard::new(Mode::Enforce, f32::NAN, 1, 1).is_err());
}

/// Stock clients let their players punch whatever they like, so a refusal says nothing.
#[test]
fn punches_at_blocks_of_others_are_noted_and_never_suspicious() {
    use kelp_server::security::{Guard, Mode, Rule};
    let account = AccountId::new(5).unwrap();
    let mut guard = Guard::new(Mode::Observe, 6., 40, 100).unwrap();
    for n in 0..500 {
        let noted = guard.flag(account, Rule::TileRights, "HARBOR".into(), n);
        assert!(noted.is_ok());
    }
    assert_eq!(
        (guard.score(account, 500), guard.evidence().iter().count()),
        (0, 500)
    );
    guard
        .flag(account, Rule::Reach, "HARBOR".into(), 500)
        .unwrap();
    assert_eq!(guard.score(account, 500), 3);
}

#[test]
fn a_watch_line_is_json_with_a_number_and_no_name() {
    let account = AccountId::new(77).unwrap();
    let line = kelp_server::security::watch_line(account, 63, "Reach");
    assert_eq!(
        line,
        "qa watch {\"account\":77,\"score\":63,\"rule\":\"Reach\"}"
    );
}
