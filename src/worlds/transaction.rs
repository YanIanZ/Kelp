use super::{GroundEdit, Policy, PolicyRecord, Tile, TileDetail, World, WorldSettings};
use crate::base::{AccountId, ComfortError, ComfortResult, TilePos, WorldId};
use crate::permissions::{AccessList, WorldAction};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// On whose behalf a change is committed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Authority {
    /// Game logic that has done its own checks. Never derived from client input.
    Server,
    Player(AccountId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct TileChange {
    pub pos: TilePos,
    pub before: Tile,
    pub after: Tile,
    /// Set if the detail changed too.
    pub detail: Option<(Option<TileDetail>, Option<TileDetail>)>,
}

/// Committed change, in position order. Replicate `after` values to clients.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldChange {
    pub world: WorldId,
    pub revision: u64,
    pub tiles: Vec<TileChange>,
}

/// Storable form of a change that has not been applied yet. Written to the
/// journal before [`World::apply_edit`], so recovery can repeat it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldEdit {
    pub world: WorldId,
    /// Revision of the world after this edit.
    pub revision: u64,
    tiles: Vec<(TilePos, [u8; 8])>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    details: Vec<(TilePos, Option<TileDetail>)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    policy: Option<Box<PolicyEdit>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ground: Option<GroundEdit>,
}

impl WorldEdit {
    fn next_of(world: &World) -> Self {
        Self {
            world: world.id.clone(),
            revision: world.revision + 1,
            tiles: Vec::new(),
            details: Vec::new(),
            policy: None,
            ground: None,
        }
    }
    pub(super) fn set_ground(&mut self, edit: GroundEdit) -> ComfortResult<()> {
        match self.ground.replace(edit) {
            None => Ok(()),
            Some(_) => Err(ComfortError::conflict("the ground changes only once")),
        }
    }
    pub(super) fn of_ground(world: &World, edit: GroundEdit) -> Self {
        Self {
            ground: Some(edit),
            ..Self::next_of(world)
        }
    }
}

/// Resulting access and settings together with the reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyEdit {
    access: AccessList,
    settings: WorldSettings,
    record: PolicyRecord,
}

/// Staged tile edits with read-your-writes semantics.
#[derive(Clone, Debug)]
pub struct WorldTransaction {
    world: WorldId,
    revision: u64,
    limit: usize,
    tiles: BTreeMap<TilePos, Tile>,
    details: BTreeMap<TilePos, Option<TileDetail>>,
    emptied: BTreeSet<TilePos>,
}

impl World {
    /// At most `limit` distinct tiles may be changed.
    pub fn begin(&self, limit: usize) -> WorldTransaction {
        WorldTransaction {
            world: self.id.clone(),
            revision: self.revision,
            limit,
            tiles: BTreeMap::new(),
            details: BTreeMap::new(),
            emptied: BTreeSet::new(),
        }
    }

    /// Checks everything and lists the effective changes without applying them.
    pub fn preview(
        &self,
        tx: &WorldTransaction,
        authority: Authority,
    ) -> ComfortResult<Vec<TileChange>> {
        if tx.world != self.id || tx.revision != self.revision {
            return Err(ComfortError::conflict("world changed, try again"));
        }
        let mut out = Vec::with_capacity(tx.tiles.len());
        for (pos, after) in &tx.tiles {
            let before = self
                .tile(*pos)
                .ok_or_else(|| ComfortError::validation("tile outside the world"))?;
            let detail = tx
                .details
                .get(pos)
                .filter(|d| d.as_ref() != self.detail(*pos));
            if before == *after && detail.is_none() {
                continue;
            }
            // Goods in a container that no tile names would be lost. It may move to another tile.
            if let Some(held) = self.detail(*pos).and_then(|d| d.container) {
                let names =
                    |d: &Option<TileDetail>| d.as_ref().is_some_and(|d| d.container == Some(held));
                let dropped = detail.is_some() && !tx.details.values().any(names);
                if dropped && !tx.emptied.contains(pos) {
                    return Err(ComfortError::conflict("Empty it before you break it."));
                }
            }
            if let Authority::Player(account) = authority {
                self.check_build(account, *pos)?;
            }
            out.push(TileChange {
                pos: *pos,
                before,
                after: *after,
                detail: detail.map(|d| (self.detail(*pos).cloned(), d.clone())),
            });
        }
        Ok(out)
    }

    /// Checks a transaction and returns it in storable form without applying it.
    pub fn stage(&self, tx: &WorldTransaction, authority: Authority) -> ComfortResult<WorldEdit> {
        let changes = self.preview(tx, authority)?;
        if changes.is_empty() {
            return Err(ComfortError::validation("nothing would change"));
        }
        Ok(WorldEdit {
            tiles: changes
                .iter()
                .map(|c| (c.pos, c.after.to_bytes()))
                .collect(),
            details: changes
                .into_iter()
                .filter_map(|c| c.detail.map(|(_, after)| (c.pos, after)))
                .collect(),
            ..WorldEdit::next_of(self)
        })
    }

    /// Checks a change of access or settings on behalf of a player and returns it
    /// in storable form, including its audit entry.
    pub fn stage_policy(
        &self,
        actor: AccountId,
        change: Policy,
        now: u64,
    ) -> ComfortResult<WorldEdit> {
        let mut access = self.access().clone();
        let mut settings = self.settings().clone();
        match &change {
            Policy::Access(change) => access.apply(actor, change)?,
            Policy::Settings(new) => {
                self.check_action(actor, WorldAction::ManageSettings, None)?;
                new.validate()?;
                settings = new.clone();
            }
        }
        if access == *self.access() && settings == *self.settings() {
            return Err(ComfortError::conflict("nothing would change"));
        }
        Ok(WorldEdit {
            policy: Some(Box::new(PolicyEdit {
                access,
                settings,
                record: PolicyRecord {
                    number: self.audit.last().map_or(1, |r| r.number + 1),
                    at: now,
                    actor,
                    change,
                },
            })),
            ..WorldEdit::next_of(self)
        })
    }

    /// Applies a stored edit. Returns `false` if the world already contains it
    /// and fails if an earlier edit is missing.
    pub fn apply_edit(&mut self, edit: &WorldEdit) -> ComfortResult<bool> {
        let d = self.dimensions();
        if edit.world != self.id
            || edit.revision > self.revision + 1
            || edit.tiles.iter().any(|(p, _)| !d.contains(*p))
            || edit.details.iter().any(|(p, _)| !d.contains(*p))
        {
            return Err(ComfortError::storage("edit does not follow this world"));
        }
        if edit.revision <= self.revision {
            return Ok(false);
        }
        if let Some(ground) = &edit.ground {
            self.ground = Some(self.with_ground(ground)?);
        }
        for (p, bytes) in &edit.tiles {
            self.grid.set(*p, Tile::from_bytes(*bytes))?;
        }
        for (p, detail) in &edit.details {
            match detail {
                Some(d) => self.details.insert(*p, d.clone()),
                None => self.details.remove(p),
            };
        }
        if let Some(policy) = &edit.policy {
            self.access = policy.access.clone();
            self.settings = policy.settings.clone();
            if self.audit.len() >= Self::MAX_AUDIT {
                self.audit.remove(0);
            }
            self.audit.push(policy.record.clone());
        }
        self.revision = edit.revision;
        Ok(true)
    }

    /// Applies all edits, or none.
    pub fn commit(
        &mut self,
        tx: WorldTransaction,
        authority: Authority,
    ) -> ComfortResult<WorldChange> {
        let tiles = self.preview(&tx, authority)?;
        for change in &tiles {
            self.grid.set(change.pos, change.after)?;
            if let Some((_, after)) = &change.detail {
                match after {
                    Some(d) => self.details.insert(change.pos, d.clone()),
                    None => self.details.remove(&change.pos),
                };
            }
        }
        self.revision += u64::from(!tiles.is_empty());
        Ok(WorldChange {
            world: self.id.clone(),
            revision: self.revision,
            tiles,
        })
    }
}

impl WorldTransaction {
    pub fn get(&self, world: &World, p: TilePos) -> Option<Tile> {
        self.tiles.get(&p).copied().or_else(|| world.tile(p))
    }
    pub fn len(&self) -> usize {
        self.tiles.len()
    }
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }
    /// Allows a tile to let go of its container. Whoever calls this moves the goods.
    pub fn empties(&mut self, p: TilePos) {
        self.emptied.insert(p);
    }
    /// Replacing the foreground discards the tile's detail.
    pub fn set(&mut self, world: &World, p: TilePos, tile: Tile) -> ComfortResult<()> {
        let old = self
            .get(world, p)
            .ok_or_else(|| ComfortError::validation("tile outside the world"))?;
        if !self.tiles.contains_key(&p) && self.tiles.len() >= self.limit {
            return Err(ComfortError::limit_exceeded(
                "too many tiles in one operation",
            ));
        }
        self.tiles.insert(p, tile);
        if old.fg != tile.fg && (world.detail(p).is_some() || self.details.contains_key(&p)) {
            self.details.insert(p, None);
        }
        Ok(())
    }
    pub fn set_detail(
        &mut self,
        world: &World,
        p: TilePos,
        detail: Option<TileDetail>,
    ) -> ComfortResult<()> {
        let tile = self
            .get(world, p)
            .ok_or_else(|| ComfortError::validation("tile outside the world"))?;
        self.set(world, p, tile)?;
        self.details.insert(p, detail);
        Ok(())
    }
}
