//! Where players may stand in a world, and what the ground does to them.
use comfort::prelude::*;

pub(crate) const EXIT: u32 = 6;
const LAVA: u32 = 4;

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
    let dx = p.body.x + p.body.width / 2. - (x as f32 + 0.5);
    let dy = p.body.y + p.body.height - (y as f32 + 1.);
    tile.fg_raw == EXIT && tile.flags.contains(TileFlags::INTERACTABLE) && dx * dx + dy * dy <= 2.25
}

// Comfort's default avatar collider is 0.8 by 1.8 tiles. The native rectangle
// is 30 pixels high. Anchor both representations at the player's feet.
const HEIGHT: f32 = 1.8;
pub(crate) const Y_OFFSET: f32 = HEIGHT * 32.0 - 30.0;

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

pub(super) fn supported(
    state: &EngineState,
    id: &WorldId,
    x: u32,
    floor: u32,
    ignore: Option<PlayerId>,
) -> Option<(f32, f32)> {
    let world = state.worlds.get(id)?;
    let ground = world.get_tile(x, floor)?;
    if floor < 2 || !ground.is_solid() || ground.fg_raw == LAVA {
        return None;
    }
    let body = Aabb2D::new(x as f32, floor as f32 - HEIGHT, 0.8, HEIGHT).ok()?;
    if world.intersects_solid(body) {
        return None;
    }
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

pub(super) fn on_lava(state: &EngineState, id: PlayerId) -> bool {
    let Some(p) = state.players.get(&id) else {
        return false;
    };
    let body = &p.body;
    let feet = body.y + body.height;
    if (feet - feet.round()).abs() > 0.01 {
        return false;
    }
    [body.x, body.x + body.width - 0.001].into_iter().any(|x| {
        state.worlds[&p.world_id]
            .get_tile(x as u32, feet.round() as u32)
            .is_some_and(|cell| cell.fg_raw == LAVA)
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
        let mut used = std::collections::BTreeSet::new();
        for i in 1..=super::super::LIMIT {
            let (x, y) = generated::landing(state, &world, false)?.unwrap();
            assert!(used.insert(x as u32));
            let player =
                state.spawn_player(SessionId::new(i as u64).unwrap(), world.clone(), x, y)?;
            let body = state.players[&player].body;
            let map = &state.worlds[&world];
            assert!(!map.intersects_solid(body));
            assert!(map
                .get_tile(x as u32, (y + body.height).round() as u32)
                .unwrap()
                .is_solid());
            assert!((y * 32. + Y_OFFSET + 30. - (y + body.height) * 32.).abs() < 0.001);
        }
        let map = state.worlds.get_mut(&world).unwrap();
        for x in 0..map.width_tiles() {
            map.set_tile(x, 0, TileCell::solid(ItemId::new(8).unwrap()))?;
        }
        assert_eq!(generated::landing(state, &world, false)?, None);
        Ok(())
    }
}
