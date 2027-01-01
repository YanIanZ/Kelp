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
    if !within_reach(actor.body, x, y) || y + 1 >= world.height_tiles() {
        return Err(denied());
    }
    let solid = TileCell::solid(brick());
    let mut inventory = actor.inventory.clone();
    let replacement = match action {
        Edit::Place if tile == TileCell::AIR => {
            if state
                .players
                .values()
                .any(|p| p.world_id == actor.world_id && overlaps(p.body, x, y))
            {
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

pub(crate) fn within_reach(body: Aabb2D, x: u32, y: u32) -> bool {
    reaches(body, x, y, 0)
}
/// The same for a punch that goes some tiles further.
pub(crate) fn reaches(body: Aabb2D, x: u32, y: u32, further: u8) -> bool {
    let far = 4. + f32::from(further);
    let dx = body.x + body.width / 2. - x as f32 - 0.5;
    let dy = body.y + body.height / 2. - y as f32 - 0.5;
    dx * dx + dy * dy <= far * far
}

pub(crate) fn overlaps(body: Aabb2D, x: u32, y: u32) -> bool {
    let (tx, ty) = (x as f32, y as f32);
    body.x < tx + 1. && body.x + body.width > tx && body.y < ty + 1. && body.y + body.height > ty
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_punch_reaches_further_and_not_without_end() {
        let body = Aabb2D {
            x: 9.5,
            y: 9.5,
            width: 1.,
            height: 1.,
        };
        // From the middle of the body to the middle of the tile.
        let far = |further| (10..20).filter(|x| reaches(body, *x, 9, further)).count();
        assert_eq!([far(0), far(1), far(2)], [4, 5, 6]);
        assert_eq!(within_reach(body, 14, 9), reaches(body, 14, 9, 0));
    }
}
