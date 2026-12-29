//! Copies Kelp worlds into Comfort's live simulation.
//!
//! Comfort stays authoritative for connected players, collisions and interest.
//! Its tile format has no liquids, damage or sparse data, so those exist only in
//! Kelp's [`World`]. Solid flags are identical in both.
use crate::base::{ComfortError, ComfortResult, TilePos};
use crate::worlds::{Tile, World, WorldChange};
use comfort::prelude::{EngineState, TileCell, WorldInstance};

pub fn cell(tile: Tile) -> TileCell {
    TileCell {
        fg_raw: u32::from(tile.fg.0),
        bg_raw: tile.bg.0,
        flags: tile.flags,
    }
}

/// Converts back. Fails for foregrounds beyond Kelp's tile IDs.
pub fn tile(cell: TileCell) -> ComfortResult<Tile> {
    let fg = crate::base::TileId(crate::base::num::convert(cell.fg_raw)?);
    let mut tile = Tile::decor(fg).with_bg(crate::base::TileId(cell.bg_raw));
    tile.flags = cell.flags;
    Ok(tile)
}

fn put(target: &mut WorldInstance, p: TilePos, tile: Tile) -> ComfortResult<()> {
    let (x, y) = (p.x as u32, p.y as u32);
    if target.get_tile(x, y) != Some(cell(tile)) {
        target.set_tile(x, y, cell(tile))?;
    }
    Ok(())
}

/// Replaces all tiles of the engine world with the same ID, creating it if
/// needed. Comfort sizes worlds by configuration and in whole chunks, so the
/// engine must be at least as large. The surplus becomes solid.
pub fn publish(world: &World, state: &mut EngineState) -> ComfortResult<()> {
    let existed = state.worlds.contains_key(world.id());
    let target = state.try_ensure_world(world.id().clone())?;
    let d = world.dimensions();
    if target.width_tiles() < u32::from(d.width()) || target.height_tiles() < u32::from(d.height())
    {
        if !existed {
            state.worlds.remove(world.id());
        }
        return Err(ComfortError::config(
            "engine worlds are smaller than this world",
        ));
    }
    let outside = Tile::solid(crate::base::TileId(u16::MAX));
    for y in 0..target.height_tiles() {
        for x in 0..target.width_tiles() {
            let p = TilePos::new(x as i32, y as i32);
            put(target, p, world.tile(p).unwrap_or(outside))?;
        }
    }
    Ok(())
}

/// Applies a committed change to an already published world.
pub fn publish_change(change: &WorldChange, state: &mut EngineState) -> ComfortResult<()> {
    let target = state
        .worlds
        .get_mut(&change.world)
        .ok_or_else(|| ComfortError::not_found("world is not published"))?;
    change
        .tiles
        .iter()
        .try_for_each(|t| put(target, t.pos, t.after))
}
