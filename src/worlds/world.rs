use super::{Ground, Tile, TileDetail, TileFlags, TileGrid};
use crate::base::{
    AccountId, ComfortError, ComfortResult, DefId, Dimensions, Seed, TilePos, TileRect, WorldId,
};
use crate::permissions::{Access, AccessChange, AccessList, WorldAction};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldCategory {
    #[default]
    Player,
    Hub,
    Event,
    Development,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorldSettings {
    pub max_players: u16,
    /// Percentage of normal gravity.
    pub gravity_percent: u16,
    pub weather: Option<DefId>,
    pub music: Option<String>,
    pub listed: bool,
}
impl Default for WorldSettings {
    fn default() -> Self {
        Self {
            max_players: 50,
            gravity_percent: 100,
            weather: None,
            music: None,
            listed: true,
        }
    }
}
impl WorldSettings {
    pub fn validate(&self) -> ComfortResult<()> {
        if (1..=1000).contains(&self.max_players) && (10..=400).contains(&self.gravity_percent) {
            Ok(())
        } else {
            Err(ComfortError::validation("world settings out of range"))
        }
    }
}

/// Area with its own access list, which replaces the world's inside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldRegion {
    pub rect: TileRect,
    pub access: AccessList,
}

/// What was changed about a world other than its tiles.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    Access(AccessChange),
    Settings(WorldSettings),
}

/// Entry of the audit log. Written in the same commit as the change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyRecord {
    /// Counts from 1, so that dropped entries are noticeable.
    pub number: u64,
    pub at: u64,
    pub actor: AccountId,
    pub change: Policy,
}

/// Everything stored besides tiles.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Header {
    pub(crate) id: WorldId,
    pub(crate) dimensions: Dimensions,
    pub(crate) category: WorldCategory,
    pub(crate) settings: WorldSettings,
    pub(crate) access: AccessList,
    pub(crate) regions: BTreeMap<DefId, WorldRegion>,
    pub(crate) spawn: TilePos,
    /// Seed and generator version that produced the original terrain.
    pub(crate) origin: Option<(Seed, u32)>,
    pub(crate) revision: u64,
    pub(crate) details: Vec<(TilePos, TileDetail)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) audit: Vec<PolicyRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ground: Option<Ground>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct World {
    pub(super) id: WorldId,
    pub category: WorldCategory,
    pub(super) settings: WorldSettings,
    pub(super) access: AccessList,
    pub(super) audit: Vec<PolicyRecord>,
    regions: BTreeMap<DefId, WorldRegion>,
    spawn: TilePos,
    pub(super) origin: Option<(Seed, u32)>,
    pub(super) revision: u64,
    pub(super) details: BTreeMap<TilePos, TileDetail>,
    pub(super) ground: Option<Ground>,
    pub(super) grid: TileGrid,
}

impl World {
    pub const MAX_REGIONS: usize = 64;
    /// Older entries of the audit log are dropped.
    pub const MAX_AUDIT: usize = 256;

    pub fn new(id: WorldId, dimensions: Dimensions) -> Self {
        Self::from_grid(id, TileGrid::new(dimensions), TilePos::new(0, 0), None)
    }
    pub(super) fn from_grid(
        id: WorldId,
        grid: TileGrid,
        spawn: TilePos,
        origin: Option<(Seed, u32)>,
    ) -> Self {
        Self {
            id,
            category: WorldCategory::default(),
            settings: WorldSettings::default(),
            access: AccessList::default(),
            audit: Vec::new(),
            regions: BTreeMap::new(),
            spawn,
            origin,
            revision: 1,
            details: BTreeMap::new(),
            ground: None,
            grid,
        }
    }
    pub(crate) fn header(&self) -> Header {
        Header {
            id: self.id.clone(),
            dimensions: self.grid.dimensions(),
            category: self.category,
            settings: self.settings.clone(),
            access: self.access.clone(),
            regions: self.regions.clone(),
            spawn: self.spawn,
            origin: self.origin,
            revision: self.revision,
            details: self.details.iter().map(|(p, d)| (*p, d.clone())).collect(),
            audit: self.audit.clone(),
            ground: self.ground.clone(),
        }
    }
    pub(crate) fn from_header(h: Header, grid: TileGrid) -> ComfortResult<Self> {
        let world = Self {
            id: h.id,
            category: h.category,
            settings: h.settings,
            access: h.access,
            regions: h.regions,
            spawn: h.spawn,
            origin: h.origin,
            revision: h.revision,
            details: h.details.into_iter().collect(),
            audit: h.audit,
            ground: h.ground,
            grid,
        };
        world.validate()?;
        Ok(world)
    }
    pub fn validate(&self) -> ComfortResult<()> {
        self.settings.validate()?;
        let d = self.grid.dimensions();
        if !d.contains(self.spawn) || self.details.keys().any(|p| !d.contains(*p)) {
            return Err(ComfortError::validation(
                "world refers to tiles outside its bounds",
            ));
        }
        if self.regions.len() > Self::MAX_REGIONS {
            return Err(ComfortError::limit_exceeded("too many regions"));
        }
        if self.audit.len() > Self::MAX_AUDIT {
            return Err(ComfortError::limit_exceeded("audit log too long"));
        }
        self.ground.as_ref().map_or(Ok(()), |g| g.validate(d))?;
        self.regions.values().try_for_each(|r| self.check_region(r))
    }
    fn check_region(&self, r: &WorldRegion) -> ComfortResult<()> {
        if r.rect.is_empty() || r.rect.intersection(&self.grid.dimensions().rect()) != r.rect {
            return Err(ComfortError::validation("region outside the world"));
        }
        Ok(())
    }

    pub fn id(&self) -> &WorldId {
        &self.id
    }
    pub fn dimensions(&self) -> Dimensions {
        self.grid.dimensions()
    }
    pub fn grid(&self) -> &TileGrid {
        &self.grid
    }
    pub fn tile(&self, p: TilePos) -> Option<Tile> {
        self.grid.get(p)
    }
    pub fn detail(&self, p: TilePos) -> Option<&TileDetail> {
        self.details.get(&p)
    }
    pub fn details(&self) -> &BTreeMap<TilePos, TileDetail> {
        &self.details
    }
    pub fn spawn(&self) -> TilePos {
        self.spawn
    }
    pub fn settings(&self) -> &WorldSettings {
        &self.settings
    }
    pub fn regions(&self) -> &BTreeMap<DefId, WorldRegion> {
        &self.regions
    }
    pub fn access(&self) -> &AccessList {
        &self.access
    }
    /// Latest changes of access and settings, oldest first.
    pub fn audit(&self) -> &[PolicyRecord] {
        &self.audit
    }
    /// Increases with every change of any kind.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Seed and generator version, if generated.
    pub fn origin(&self) -> Option<(Seed, u32)> {
        self.origin
    }

    pub fn set_spawn(&mut self, p: TilePos) -> ComfortResult<()> {
        if !self.grid.dimensions().contains(p) {
            return Err(ComfortError::validation("spawn outside the world"));
        }
        self.spawn = p;
        self.revision += 1;
        Ok(())
    }
    pub fn update_settings(&mut self, settings: WorldSettings) -> ComfortResult<()> {
        settings.validate()?;
        self.settings = settings;
        self.revision += 1;
        Ok(())
    }
    /// The first claimant becomes the owner.
    pub fn claim(&mut self, account: AccountId) -> ComfortResult<()> {
        if self.access.owner().is_some() {
            return Err(ComfortError::conflict("world already has an owner"));
        }
        self.access = AccessList::owned_by(account);
        self.revision += 1;
        Ok(())
    }
    /// Changes sharing or ownership through the list's own checks.
    pub fn update_access<T>(
        &mut self,
        edit: impl FnOnce(&mut AccessList) -> ComfortResult<T>,
    ) -> ComfortResult<T> {
        let out = edit(&mut self.access)?;
        self.revision += 1;
        Ok(out)
    }
    /// Adds or replaces a region. Regions may not overlap.
    pub fn set_region(&mut self, id: DefId, region: WorldRegion) -> ComfortResult<()> {
        self.check_region(&region)?;
        if self
            .regions
            .iter()
            .any(|(k, r)| *k != id && r.rect.intersects(&region.rect))
        {
            return Err(ComfortError::conflict("region overlaps another region"));
        }
        if !self.regions.contains_key(&id) && self.regions.len() >= Self::MAX_REGIONS {
            return Err(ComfortError::limit_exceeded("too many regions"));
        }
        self.regions.insert(id, region);
        self.revision += 1;
        Ok(())
    }
    pub fn remove_region(&mut self, id: &DefId) -> Option<WorldRegion> {
        let removed = self.regions.remove(id);
        self.revision += u64::from(removed.is_some());
        removed
    }
    pub fn region_at(&self, p: TilePos) -> Option<(&DefId, &WorldRegion)> {
        self.regions.iter().find(|(_, r)| r.rect.contains(p))
    }

    /// Effective access of a player at a position.
    pub fn access_at(&self, account: AccountId, p: TilePos) -> Access {
        let world = self.access.level(account);
        // Being banned from the world or owning it is not overridden by regions.
        if matches!(world, Access::None | Access::Owner) {
            return world;
        }
        if let Some(may) = self.area_permits(account, WorldAction::ModifyObjects, p) {
            return may.map_or(Access::Visit, |()| Access::Build);
        }
        self.region_at(p)
            .map_or(world, |(_, r)| r.access.level(account))
    }
    /// Whether a player may do something, at a position if the action has one.
    /// Worlds without an owner stay open for editing, except where a region says
    /// otherwise, and nobody can manage them.
    pub fn check_action(
        &self,
        account: AccountId,
        action: WorldAction,
        at: Option<TilePos>,
    ) -> ComfortResult<()> {
        let denied = || Err(ComfortError::forbidden("no rights for this here"));
        let level = self.access.level(account);
        let (Some(p), true) = (at, action.is_local()) else {
            return match action.is_local() || self.access.owner().is_none() {
                true => denied(),
                false => self.access.permit(account, action),
            };
        };
        let tile = self
            .tile(p)
            .ok_or_else(|| ComfortError::validation("tile outside the world"))?;
        if tile.has(TileFlags::PROTECTED) && action != WorldAction::InteractProtected {
            return Err(ComfortError::forbidden("tile is protected"));
        }
        if let Some(may) = self.area_permits(account, action, p) {
            return may;
        }
        // Same precedence as [`Self::access_at`].
        let list = match self.region_at(p) {
            _ if matches!(level, Access::None | Access::Owner) => &self.access,
            Some((_, region)) => &region.access,
            None if self.access.owner().is_none() => return Ok(()),
            None => &self.access,
        };
        let foreign = self
            .detail(p)
            .and_then(|d| d.owner)
            .is_some_and(|o| o != account);
        if list.allows(account, action)
            && (!foreign || list.allows(account, WorldAction::ManageLocks))
        {
            Ok(())
        } else {
            denied()
        }
    }
    /// Whether a player may change this tile. Protected tiles never may.
    pub fn check_build(&self, account: AccountId, p: TilePos) -> ComfortResult<()> {
        let tile = self
            .tile(p)
            .ok_or_else(|| ComfortError::validation("tile outside the world"))?;
        if tile.has(TileFlags::PROTECTED) {
            return Err(ComfortError::forbidden("tile is protected"));
        }
        for action in [WorldAction::Place, WorldAction::Break] {
            match self.area_permits(account, action, p) {
                Some(Ok(())) if action == WorldAction::Break => return Ok(()),
                Some(Err(e)) => return Err(e),
                _ => {}
            }
        }
        let owns_tile = self
            .detail(p)
            .and_then(|d| d.owner)
            .is_none_or(|o| o == account);
        let list = match self.region_at(p) {
            Some((_, r)) if !matches!(self.access.level(account), Access::None | Access::Owner) => {
                &r.access
            }
            _ => &self.access,
        };
        let builds = [WorldAction::Place, WorldAction::Break]
            .iter()
            .all(|a| list.allows(account, *a));
        if builds && (owns_tile || list.allows(account, WorldAction::ManageLocks)) {
            Ok(())
        } else {
            Err(ComfortError::forbidden("no building rights here"))
        }
    }
}
