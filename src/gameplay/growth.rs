//! Planting and harvesting. World and economy have separate commit points, so
//! the order is fixed: seeds are taken before planting, and the plant is removed
//! before the harvest is granted. A crash in between can lose, never duplicate.
use super::LootTable;
use crate::base::{AccountId, ComfortError, ComfortResult, ContainerId, GameRng, ItemId, TilePos};
use crate::economy::{Bundle, TransactionBuilder};
use crate::items::{ItemCatalog, ItemCategory};
use crate::worlds::{Authority, Tile, TileDetail, World, WorldTransaction};

/// 0 to 100.
pub fn growth_percent(planted_at: u64, ripens_after_ms: u64, now: u64) -> u8 {
    let age = now.saturating_sub(planted_at).min(ripens_after_ms);
    (u128::from(age) * 100 / u128::from(ripens_after_ms.max(1))) as u8
}

/// Stages a plant on open ground. Commit after the seed was paid for.
pub fn plant(
    world: &World,
    catalog: &ItemCatalog,
    account: AccountId,
    at: TilePos,
    seed: ItemId,
    now: u64,
) -> ComfortResult<WorldTransaction> {
    let item = catalog.require(seed)?;
    let tile = u16::try_from(seed.get()).map(crate::base::TileId);
    let (true, Ok(tile)) = (item.category == ItemCategory::Seed, tile) else {
        return Err(ComfortError::validation("item cannot be planted"));
    };
    let old = world
        .tile(at)
        .ok_or_else(|| ComfortError::validation("tile outside the world"))?;
    if !old.is_open() || !world.grid().is_solid(at.offset(0, 1)) {
        return Err(ComfortError::conflict(
            "needs an open tile above solid ground",
        ));
    }
    let mut tx = world.begin(1);
    tx.set(world, at, Tile::decor(tile).with_bg(old.bg))?;
    let detail = TileDetail {
        owner: Some(account),
        planted: Some((seed, now)),
        ..TileDetail::default()
    };
    tx.set_detail(world, at, Some(detail))?;
    world.preview(&tx, Authority::Player(account))?;
    Ok(tx)
}

/// Stages removal of a ripe plant and rolls its harvest. The transaction key
/// contains position and planting time, so each plant pays out once.
#[allow(clippy::too_many_arguments)]
pub fn harvest<'a>(
    world: &World,
    catalog: &ItemCatalog,
    loot: impl FnOnce(&crate::base::DefId) -> ComfortResult<&'a LootTable>,
    rng: &mut GameRng,
    account: AccountId,
    bag: ContainerId,
    at: TilePos,
    now: u64,
) -> ComfortResult<(WorldTransaction, TransactionBuilder, Bundle)> {
    let (seed, planted_at) = world
        .detail(at)
        .and_then(|d| d.planted)
        .ok_or_else(|| ComfortError::not_found("nothing is planted here"))?;
    let growth = catalog
        .require(seed)?
        .growth
        .as_ref()
        .ok_or_else(|| ComfortError::internal("seed without growth"))?;
    if growth_percent(planted_at, growth.ripens_after_ms, now) < 100 {
        return Err(ComfortError::conflict("not ripe yet"));
    }
    let old = world.tile(at).unwrap_or(Tile::AIR);
    let mut tx = world.begin(1);
    tx.set(world, at, Tile::AIR.with_bg(old.bg))?;
    world.preview(&tx, Authority::Player(account))?;
    let bundle = loot(&growth.loot)?.roll(rng)?;
    let key = format!("harvest:{}:{},{}:{planted_at}", world.id(), at.x, at.y);
    let reward = TransactionBuilder::new(&key, "harvest")?.reward(account, bag, &bundle);
    Ok((tx, reward, bundle))
}
