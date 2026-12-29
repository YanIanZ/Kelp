//! Deterministic Kelp terrain, written only into new Comfort world instances.
use comfort::prelude::*;

pub(crate) const EXIT: u32 = 6;
const DIRT: u32 = 2;
const ROCK: u32 = 10;
const LAVA: u32 = 4;
const BEDROCK: u32 = 8;
const CAVE_WALL: u16 = 14;

// Stable across processes, independent of creation order.
struct TerrainSeed(u64);
impl TerrainSeed {
    fn next(&mut self, bound: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 32) as u32 % bound
    }
}

fn generate(world: &mut WorldInstance) -> ComfortResult<()> {
    let (w, h) = (world.width_tiles(), world.height_tiles());
    if w < 16 || h < 24 || w.checked_mul(h).is_none_or(|n| n > 65536) {
        return Err(ComfortError::validation("unsupported terrain geometry"));
    }
    let mut rng = TerrainSeed(
        world
            .id
            .as_str()
            .bytes()
            .fold(17u64, |s, b| s.wrapping_mul(131).wrapping_add(u64::from(b))),
    );
    let base = h / 2 + rng.next(3);
    let mut surface = vec![base; w as usize];
    // Keep the central landing flat. Walk independently towards each edge.
    for side in [-1, 1] {
        let mut y = base;
        for distance in 5..=w / 2 {
            let x = (w / 2) as i32 + side * distance as i32;
            if x >= w as i32 {
                break;
            }
            if distance % 3 == 0 {
                y = (y + rng.next(3) - 1).clamp(base - h / 10, base + h / 10);
            }
            surface[x as usize] = y;
        }
    }
    let solid = |id: u32| {
        ItemId::new(u64::from(id))
            .map(TileCell::solid)
            .ok_or_else(|| ComfortError::validation("terrain item"))
    };
    let mut dirt = solid(DIRT)?;
    dirt.bg_raw = CAVE_WALL;
    let mut rock = solid(ROCK)?;
    rock.bg_raw = CAVE_WALL;
    let bedrock = solid(BEDROCK)?;
    for (x, &top) in surface.iter().enumerate() {
        for y in top..h {
            let tile = if y >= h - 2 {
                bedrock
            } else if y - top >= 4 && rng.next(100) < (y - top).min(38) {
                rock
            } else {
                dirt
            };
            world.set_tile(x as u32, y, tile)?;
        }
    }
    // Carve small underground pockets without breaking the upper crust or foundation.
    let hollow = TileCell {
        bg_raw: CAVE_WALL,
        ..TileCell::AIR
    };
    for _ in 0..w / 7 {
        let cx = 5 + rng.next(w - 10);
        let cy = base + 4 + rng.next(h - base - 8);
        let rx = 2 + rng.next(4);
        for x in cx - rx..=(cx + rx).min(w - 1) {
            for y in cy - 2..=cy + 2 {
                if y >= surface[x as usize] + 4
                    && y < h - 2
                    && 4 * x.abs_diff(cx).pow(2) + rx * rx * y.abs_diff(cy).pow(2) <= 4 * rx * rx
                {
                    world.set_tile(x, y, hollow)?;
                }
            }
        }
    }
    // Two shallow vents outside the entrance and isolated magma at depth.
    let mut lava = solid(LAVA)?;
    lava.bg_raw = CAVE_WALL;
    for x in 0..w {
        if x == w / 4 || x == w - w / 4 {
            world.set_tile(x, surface[x as usize], lava)?;
        }
        if rng.next(4) == 0 {
            world.set_tile(x, h - 3, lava)?;
        }
    }
    let mut pedestal = bedrock;
    pedestal.flags.0 |= TileFlags::PROTECTED.0;
    world.set_tile(w / 2, base, pedestal)?;
    world.set_tile(
        w / 2,
        base - 1,
        TileCell {
            fg_raw: EXIT,
            bg_raw: 0,
            flags: TileFlags(TileFlags::INTERACTABLE.0 | TileFlags::PROTECTED.0),
        },
    )?;
    Ok(())
}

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

pub(super) fn landing(state: &mut EngineState, id: &WorldId) -> ComfortResult<Option<(f32, f32)>> {
    if !state.worlds.contains_key(id) {
        let world = state.try_ensure_world(id.clone())?;
        if let Err(error) = generate(world) {
            state.worlds.remove(id);
            return Err(error);
        }
    }
    safe_position(state, id, None)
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
    use super::*;

    fn tiles(world: &WorldInstance) -> Vec<TileCell> {
        (0..world.height_tiles())
            .flat_map(|y| (0..world.width_tiles()).map(move |x| world.get_tile(x, y).unwrap()))
            .collect()
    }

    #[tokio::test]
    async fn stable_seed_and_no_regeneration() -> ComfortResult<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let id = WorldId::parse("Cove42")?;
        let spawn = landing(state, &id)?.unwrap();
        let original = tiles(&state.worlds[&id]);
        state.worlds.remove(&id);
        let other = WorldId::parse("REEF")?;
        landing(state, &other)?;
        assert!(original != tiles(&state.worlds[&other]));
        assert_eq!(landing(state, &WorldId::parse("COVE42")?)?, Some(spawn));
        assert!(original == tiles(&state.worlds[&id]));
        let world = state.worlds.get_mut(&id).unwrap();
        let edit_y = world.height_tiles() - 3;
        world.set_tile(1, edit_y, TileCell::AIR)?;
        landing(state, &id)?;
        assert_eq!(state.worlds[&id].get_tile(1, edit_y), Some(TileCell::AIR));
        Ok(())
    }

    #[tokio::test]
    async fn landing_is_supported_and_never_overlaps() -> ComfortResult<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let world = WorldId::parse("KELP")?;
        let mut used = std::collections::BTreeSet::new();
        for i in 1..=super::super::LIMIT {
            let (x, y) = landing(state, &world)?.unwrap();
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
        assert_eq!(landing(state, &world)?, None);
        Ok(())
    }
}
