//! Planting and harvesting. A seed, its plant and its fruit change in one commit: the tile
//! edit travels with the items, so a crash leaves either the state before or the one after.
use super::LootTable;
use crate::base::{
    AccountId, ComfortError, ComfortResult, ContainerId, DefId, ItemId, Seed, TilePos,
};
use crate::economy::{Bundle, Economy, Prepared, TransactionBuilder};
use crate::items::{ItemCatalog, ItemCategory};
use crate::worlds::{Authority, Tile, TileDetail, World, WorldEdit};

/// Whoever works on a tile, and everything that changes with it.
#[derive(Clone, Copy)]
pub struct Field<'a> {
    pub world: &'a World,
    pub catalog: &'a ItemCatalog,
    pub economy: &'a Economy,
    pub account: AccountId,
    pub bag: ContainerId,
    pub at: TilePos,
    pub now: u64,
}

/// A change that is checked but not stored. Store it with
/// [`crate::storage::Repository::commit`], then pass the edit to [`World::apply_edit`].
#[derive(Debug)]
pub struct Work {
    pub prepared: Prepared,
    pub edit: WorldEdit,
}

/// 0 to 100.
pub fn growth_percent(planted_at: u64, ripens_after_ms: u64, now: u64) -> u8 {
    let age = now.saturating_sub(planted_at).min(ripens_after_ms);
    (u128::from(age) * 100 / u128::from(ripens_after_ms.max(1))) as u8
}

impl Field<'_> {
    /// Takes a seed out of the bag and puts its plant on open ground.
    pub fn plant(&self, seed: ItemId) -> ComfortResult<Work> {
        let Self { world, at, .. } = *self;
        let item = self.catalog.require(seed)?;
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
            owner: Some(self.account),
            planted: Some((seed, self.now)),
            ..TileDetail::default()
        };
        tx.set_detail(world, at, Some(detail))?;
        let edit = world.stage(&tx, Authority::Player(self.account))?;
        let containers = self.economy.containers();
        let mut items = containers.begin();
        items.remove(containers, self.bag, seed, 1)?;
        let prepared = self.economy.prepare_terrain(items, edit.clone())?;
        Ok(Work { prepared, edit })
    }

    /// Exchanges a ripe plant for its fruit. The draw depends only on `luck` and on the
    /// plant, so trying again after a failure cannot improve it.
    pub fn harvest<'a>(
        &self,
        loot: impl FnOnce(&DefId) -> ComfortResult<&'a LootTable>,
        luck: Seed,
    ) -> ComfortResult<(Work, Bundle)> {
        let Self { world, at, .. } = *self;
        let (seed, planted_at) = world
            .detail(at)
            .and_then(|d| d.planted)
            .ok_or_else(|| ComfortError::not_found("nothing is planted here"))?;
        let growth = self
            .catalog
            .require(seed)?
            .growth
            .as_ref()
            .ok_or_else(|| ComfortError::internal("seed without growth"))?;
        if growth_percent(planted_at, growth.ripens_after_ms, self.now) < 100 {
            return Err(ComfortError::conflict("not ripe yet"));
        }
        let old = world.tile(at).unwrap_or(Tile::AIR);
        let mut tx = world.begin(1);
        tx.set(world, at, Tile::AIR.with_bg(old.bg))?;
        let edit = world.stage(&tx, Authority::Player(self.account))?;
        let cycle = format!("harvest:{}:{},{}:{planted_at}", world.id(), at.x, at.y);
        let bundle = loot(&growth.loot)?.roll(&mut luck.derive(&cycle).rng())?;
        // The revision tells two plants apart if the clock was set back.
        let key = format!("{cycle}:{}", world.revision());
        let reward =
            TransactionBuilder::new(&key, "harvest")?.reward(self.account, self.bag, &bundle);
        let prepared = self.economy.prepare(self.catalog, reward, self.now)?;
        if prepared.is_replay() {
            return Err(ComfortError::conflict("this harvest was already paid out"));
        }
        let prepared = prepared.with_world(edit.clone());
        Ok((Work { prepared, edit }, bundle))
    }
}
