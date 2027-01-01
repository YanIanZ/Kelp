//! Where players may stand in a world, and what the ground does to them.
use comfort::prelude::*;

pub(crate) const EXIT: u32 = 6;

pub(super) fn at_exit(state: &EngineState, player: PlayerId, x: u32, y: u32) -> bool {
    let Some(p) = state.players.get(&player) else {
        return false;
    };
    let Some(tile) = state
        .worlds
        .get(&p.world_id)
        .and_then(|world| world.get_tile(x, y))
    else {
        return false;
    };
    tile.fg_raw == EXIT && tile.flags.contains(TileFlags::INTERACTABLE) && touches(p.body, x, y)
}
/// Whether somebody stands at a door.
pub(super) fn touches(body: Aabb2D, x: u32, y: u32) -> bool {
    let dx = body.x + body.width / 2. - (x as f32 + 0.5);
    let dy = body.y + body.height - (y as f32 + 1.);
    dx * dx + dy * dy <= 2.25
}
/// The place of a player who comes out of a door.
pub(super) fn inside(x: u32, y: u32) -> (f32, f32) {
    (x as f32 + (1. - WIDTH) / 2., y as f32 + 1. - HEIGHT)
}

/// Size of an avatar as clients draw it, 20 by 30 pixels. With Comfort's default of 0.8 by
/// 1.8 tiles players would get stuck where their screen shows a way.
/// Height of a new player before [`shrink`].
pub(super) const ENTRY: f32 = 1.8;
pub(super) const WIDTH: f32 = 20.0 / 32.0;
pub(super) const HEIGHT: f32 = 30.0 / 32.0;
/// Clients stop a little inside of what they touch.
const TOUCH: f32 = 0.13;

/// Gives a player who has just entered the size of an avatar, at the same place.
pub(super) fn shrink(state: &mut EngineState, id: PlayerId) -> ComfortResult<()> {
    let missing = || ComfortError::not_found("player");
    let body = &mut state.players.get_mut(&id).ok_or_else(missing)?.body;
    let feet = body.y + body.height;
    *body = Aabb2D::new(body.x, feet - HEIGHT, WIDTH, HEIGHT)?;
    Ok(())
}

/// Where Comfort can create a player who is to stand at `(x, y)`: it makes them taller than they
/// are here, so below a low ceiling they have to begin somewhere else.
pub(super) fn birthplace(
    state: &EngineState,
    id: &WorldId,
    (x, y): (f32, f32),
) -> Option<(f32, f32)> {
    let world = state.worlds.get(id)?;
    let free = |&(x, y): &(f32, f32)| {
        y >= 0. && Aabb2D::new(x, y, 0.8, ENTRY).is_ok_and(|b| !world.intersects_solid(b))
    };
    let all = (0..world.height_tiles().saturating_sub(1))
        .flat_map(|y| (0..world.width_tiles()).map(move |x| (x as f32, y as f32)));
    std::iter::once((x, y + HEIGHT - ENTRY))
        .chain(all)
        .find(free)
}

/// A player in a world, without a connection.
#[cfg(test)]
pub(super) fn enter(
    state: &mut EngineState,
    session: u64,
    world: &WorldId,
    (x, y): (f32, f32),
) -> ComfortResult<PlayerId> {
    let session = SessionId::new(session).expect("nonzero");
    let id = state.spawn_player(session, world.clone(), x, y + HEIGHT - ENTRY)?;
    shrink(state, id)?;
    Ok(id)
}

/// Moves a player to where their client shows them. Refuses solid places and ways through
/// walls. A step of less than a wall and an avatar cannot pass one.
pub(super) fn walk(state: &mut EngineState, id: PlayerId, x: f32, y: f32) -> ComfortResult<()> {
    let missing = || ComfortError::not_found("player");
    let player = state.players.get(&id).ok_or_else(missing)?;
    let world = state.worlds.get(&player.world_id).ok_or_else(missing)?;
    let from = player.body;
    let free = |x: f32, y: f32| {
        let (width, height) = (WIDTH - 2. * TOUCH, HEIGHT - 2. * TOUCH);
        // Players may jump above the world.
        let body = Aabb2D::new(x + TOUCH, (y + TOUCH).max(0.), width, height);
        body.is_ok_and(|b| !world.intersects_solid(b))
    };
    let (dx, dy) = (x - from.x, y - from.y);
    let far = dx.hypot(dy);
    let steps = if far < 1.5 {
        1
    } else {
        (far / 0.4).ceil() as u32
    };
    let blocked = (1..=steps).any(|n| {
        let part = n as f32 / steps as f32;
        !free(from.x + dx * part, from.y + dy * part)
    });
    if blocked {
        return Err(ComfortError::validation("the way is blocked"));
    }
    let body = Aabb2D::new(x, y, WIDTH, HEIGHT)?;
    state.players.get_mut(&id).ok_or_else(missing)?.body = body;
    Ok(())
}

pub(super) fn safe_position(
    state: &EngineState,
    id: &WorldId,
    ignore: Option<PlayerId>,
) -> ComfortResult<Option<(f32, f32)>> {
    let world = state
        .worlds
        .get(id)
        .ok_or_else(|| ComfortError::not_found("missing world"))?;
    let width = world.width_tiles();
    // At the door like everybody else, whoever stands there and whatever is built above it.
    let door = |y: &u32| {
        world
            .get_tile(width / 2, *y)
            .is_some_and(|t| t.fg_raw == EXIT)
    };
    if let Some(y) = (0..world.height_tiles()).find(door) {
        if let Some(body) = standing(world, width / 2, y + 1) {
            return Ok(Some((body.x, body.y)));
        }
    }
    for i in 0..width {
        let x = if i % 2 == 0 {
            width / 2 + i / 2
        } else {
            width / 2 - i.div_ceil(2)
        };
        let Some(top) =
            (0..world.height_tiles()).find(|&y| world.get_tile(x, y).is_some_and(|t| t.is_solid()))
        else {
            continue;
        };
        if let Some(pos) = supported(state, id, x, top, ignore) {
            return Ok(Some(pos));
        }
    }
    Ok(None)
}

/// An avatar on this block, if there is room for one.
pub(super) fn standing(world: &WorldInstance, x: u32, floor: u32) -> Option<Aabb2D> {
    let ground = world.get_tile(x, floor)?;
    if floor < 2 || !ground.is_solid() || super::blocks::hurts(ground.fg_raw) {
        return None;
    }
    let body = Aabb2D::new(x as f32, floor as f32 - HEIGHT, WIDTH, HEIGHT).ok()?;
    (!world.intersects_solid(body)).then_some(body)
}

fn supported(
    state: &EngineState,
    id: &WorldId,
    x: u32,
    floor: u32,
    ignore: Option<PlayerId>,
) -> Option<(f32, f32)> {
    let body = standing(state.worlds.get(id)?, x, floor)?;
    let occupied = state.players.iter().any(|(pid, p)| {
        let b = &p.body;
        Some(*pid) != ignore
            && &p.world_id == id
            && b.x < body.x + body.width
            && body.x < b.x + b.width
            && b.y < body.y + body.height
            && body.y < b.y + b.height
    });
    (!occupied).then_some((body.x, body.y))
}

/// Whether somebody stands on lava, spikes or anything else that hurts. Clients tell by
/// themselves when a player touches spikes from the side.
pub(super) fn hurt(state: &EngineState, id: PlayerId) -> bool {
    let Some(p) = state.players.get(&id) else {
        return false;
    };
    let body = &p.body;
    let feet = body.y + body.height;
    if (feet - feet.round()).abs() > TOUCH {
        return false;
    }
    [body.x, body.x + body.width - 0.001].into_iter().any(|x| {
        state.worlds[&p.world_id]
            .get_tile(x as u32, feet.round() as u32)
            .is_some_and(|cell| super::blocks::hurts(cell.fg_raw))
    })
}

#[cfg(test)]
mod tests {
    use super::super::generated;
    use super::*;

    #[tokio::test]
    async fn landing_is_supported_and_never_overlaps() -> ComfortResult<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let world = WorldId::parse("KELP")?;
        // Everybody comes out of the same door.
        let door = generated::landing(state, &world, false)?.unwrap();
        for i in 1..=3 {
            enter(state, i, &world, door)?;
            assert_eq!(generated::landing(state, &world, false)?, Some(door));
        }
        let (x, y) = (door.0 as u32, (door.1 + HEIGHT).round() as u32 - 1);
        let map = state.worlds.get_mut(&world).unwrap();
        map.set_tile(x, y, TileCell::AIR)?;
        // Without a door each one gets a place of their own.
        let mut used = std::collections::BTreeSet::from([x]);
        for i in 4..=super::super::LIMIT {
            let (x, y) = generated::landing(state, &world, false)?.unwrap();
            assert!(used.insert(x as u32));
            let player = enter(state, i as u64, &world, (x, y))?;
            let body = state.players[&player].body;
            let map = &state.worlds[&world];
            assert!(!map.intersects_solid(body));
            assert!(map
                .get_tile(x as u32, (y + body.height).round() as u32)
                .unwrap()
                .is_solid());
            assert!((body.y - y).abs() < 0.001);
        }
        let map = state.worlds.get_mut(&world).unwrap();
        for x in 0..map.width_tiles() {
            map.set_tile(x, 0, TileCell::solid(ItemId::new(8).unwrap()))?;
        }
        assert_eq!(generated::landing(state, &world, false)?, None);
        Ok(())
    }

    #[tokio::test]
    async fn a_block_above_the_door_moves_nobody() -> ComfortResult<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let world = WorldId::parse("KELP")?;
        let at = generated::landing(state, &world, false)?.unwrap();
        let (x, y) = (at.0 as u32, (at.1 + HEIGHT).round() as u32 - 1);
        let rock = TileCell::solid(ItemId::new(10).unwrap());
        let map = state.worlds.get_mut(&world).unwrap();
        assert_eq!(map.get_tile(x, y).unwrap().fg_raw, EXIT);
        map.set_tile(x, y - 1, rock)?;
        assert_eq!(safe_position(state, &world, None)?, Some(at));
        // Comfort would refuse to make somebody that tall there.
        let begin = birthplace(state, &world, at).unwrap();
        assert!(begin.1 + ENTRY <= y as f32);
        let session = SessionId::new(1).unwrap();
        let id = state.spawn_player(session, world.clone(), begin.0, begin.1)?;
        shrink(state, id)?;
        state.teleport_player(id, at.0, at.1)?;
        assert!(at_exit(state, id, x, y));
        Ok(())
    }

    #[tokio::test]
    async fn walls_stop_players_and_low_ways_do_not() -> ComfortResult<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let world = WorldId::parse("KELP")?;
        let (x, y) = generated::landing(state, &world, false)?.unwrap();
        let id = enter(state, 1, &world, (x, y))?;
        let rock = TileCell::solid(ItemId::new(10).unwrap());
        let (cx, floor) = (x as u32, (y + HEIGHT).round() as u32);
        let map = state.worlds.get_mut(&world).unwrap();
        // A way that is one tile high, and a wall further on.
        for dx in 2..5 {
            map.set_tile(cx + dx, floor - 2, rock)?;
        }
        for up in 1..9 {
            map.set_tile(cx + 8, floor - up, rock)?;
        }
        for n in 1..=70 {
            walk(state, id, x + n as f32 * 0.1, y)?;
        }
        let here = state.players[&id].body;
        // Into the wall, through it at once, and into the ground.
        for (to, down) in [(7.8, 0.), (9.2, 0.), (12., 0.), (7., 0.5)] {
            assert!(walk(state, id, x + to, y + down).is_err(), "{to} {down}");
            assert_eq!(state.players[&id].body, here);
        }
        // Touching both is what clients do.
        walk(state, id, x + 7.45, y + 0.05)
    }
}
