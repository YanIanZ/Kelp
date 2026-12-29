//! Per-account return point. Never trust a client-supplied world or position.
use super::terrain;
use comfort::prelude::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Checkpoint {
    pub world: WorldId,
    pub x: u32,
    pub floor: u32,
}

impl Checkpoint {
    pub fn capture(state: &EngineState, id: PlayerId) -> Option<Self> {
        let p = state.players.get(&id)?;
        let floor = p.body.y + p.body.height;
        if (floor - floor.round()).abs() > 0.01 {
            return None;
        }
        let target = Self {
            world: p.world_id.clone(),
            x: (p.body.x + p.body.width / 2.).floor() as u32,
            floor: floor.round() as u32,
        };
        target.position(state, &p.world_id, Some(id))?;
        Some(target)
    }

    pub fn position(
        &self,
        state: &EngineState,
        world: &WorldId,
        ignore: Option<PlayerId>,
    ) -> Option<(f32, f32)> {
        if world != &self.world {
            return None;
        }
        terrain::supported(state, world, self.x, self.floor, ignore)
    }
}

pub(super) fn equip(state: &mut EngineState, player: PlayerId) -> ComfortResult<()> {
    let inv = &mut state
        .players
        .get_mut(&player)
        .ok_or_else(|| ComfortError::not_found("player"))?
        .inventory;
    for (raw, slug, name) in [
        (18, "fist", "Fist"),
        (32, "wrench", "Wrench"),
        (2, "dirt", "Dirt"),
        (10, "rock", "Rock"),
    ] {
        let id = ItemId::new(raw).unwrap();
        if state.items.get(id).is_none() {
            state.items.register(ItemDef {
                id,
                slug: SlugId::parse(slug)?,
                display_name: name.into(),
                max_stack: if matches!(raw, 2 | 10) { 200 } else { 1 },
                tradeable: false,
                placeable_solid: matches!(raw, 2 | 10),
            })?;
        }
        if matches!(raw, 18 | 32) && inv.count_of(id) == 0 {
            inv.try_add(&state.items, id, 1)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::generated;
    use super::*;

    #[tokio::test]
    async fn revalidate_checkpoint_and_starter_tools() -> ComfortResult<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let state = engine.state_mut();
        let world = WorldId::parse("COVE42")?;
        let (x, y) = generated::landing(state, &world, false)?.unwrap();
        let id = state.spawn_player(SessionId::new(1).unwrap(), world.clone(), x, y)?;
        equip(state, id)?;
        equip(state, id)?;
        for raw in [18, 32] {
            assert_eq!(
                state.players[&id]
                    .inventory
                    .count_of(ItemId::new(raw).unwrap()),
                1
            );
        }
        let saved = Checkpoint::capture(state, id).unwrap();
        assert!(saved.position(state, &world, None).is_none());
        assert!(saved
            .position(state, &WorldId::parse("REEF")?, Some(id))
            .is_none());
        assert!(!terrain::on_lava(state, id));
        state.worlds.get_mut(&world).unwrap().set_tile(
            saved.x,
            saved.floor,
            TileCell::solid(ItemId::new(4).unwrap()),
        )?;
        assert!(terrain::on_lava(state, id));
        assert!(Checkpoint::capture(state, id).is_none());
        assert!(saved.position(state, &world, Some(id)).is_none());
        let (x, y) = terrain::safe_position(state, &world, Some(id))?.unwrap();
        state.teleport_player(id, x, y)?;
        assert!(!terrain::on_lava(state, id));
        Ok(())
    }
}
