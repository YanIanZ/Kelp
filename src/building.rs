//! Server-side building rules for the isolated REEF workshop.
//! Wire exposure requires a matching item catalog and observer tile updates.
use comfort::prelude::*;

#[derive(Clone, Copy)]
pub enum Edit {
    Place,
    Harvest,
}

fn brick() -> ItemId {
    ItemId::new(30001).expect("nonzero workshop item")
}

pub fn register(state: &mut EngineState) -> ComfortResult<()> {
    state.items.register(ItemDef {
        id: brick(),
        slug: SlugId::parse("reef_brick")?,
        display_name: "Reef brick".into(),
        max_stack: 100,
        tradeable: true,
        placeable_solid: true,
    })
}

pub(crate) fn edit(
    state: &mut EngineState,
    player: PlayerId,
    session: SessionId,
    x: u32,
    y: u32,
    action: Edit,
) -> ComfortResult<()> {
    let denied = || ComfortError::forbidden("invalid workshop edit");
    let actor = state.players.get(&player).ok_or_else(denied)?;
    if actor.session_id != session || actor.world_id.as_str() != "REEF" {
        return Err(denied());
    }
    let world = state.worlds.get_mut(&actor.world_id).ok_or_else(denied)?;
    let tile = world.get_tile(x, y).ok_or_else(denied)?;
    let (tx, ty) = (x as f32, y as f32);
    let dx = actor.body.x + actor.body.width / 2. - tx - 0.5;
    let dy = actor.body.y + actor.body.height / 2. - ty - 0.5;
    if dx * dx + dy * dy > 16. || y + 1 >= world.height_tiles() {
        return Err(denied());
    }
    let solid = TileCell::solid(brick());
    let mut inventory = actor.inventory.clone();
    let replacement = match action {
        Edit::Place if tile == TileCell::AIR => {
            if state.players.values().any(|p| {
                let b = &p.body;
                p.world_id == actor.world_id
                    && b.x < tx + 1.
                    && b.x + b.width > tx
                    && b.y < ty + 1.
                    && b.y + b.height > ty
            }) {
                return Err(denied());
            }
            inventory.try_remove(brick(), 1)?;
            solid
        }
        Edit::Harvest if tile == solid => {
            inventory.try_add(&state.items, brick(), 1)?;
            TileCell::AIR
        }
        _ => return Err(denied()),
    };
    let actor = state.players.get_mut(&player).ok_or_else(denied)?;
    world.set_tile(x, y, replacement)?;
    actor.inventory = inventory;
    Ok(())
}
