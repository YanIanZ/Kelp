use super::World;
use crate::base::{ComfortError, ComfortResult, WorldId};
use std::collections::BTreeMap;

struct Loaded {
    world: World,
    last_used: u64,
    saved_revision: u64,
}

/// Worlds in memory. Performs no I/O: callers store the bytes it hands out and
/// report success, so an unsaved world can never be unloaded by accident.
pub struct WorldManager {
    worlds: BTreeMap<WorldId, Loaded>,
    capacity: usize,
}

impl WorldManager {
    pub fn new(capacity: usize) -> Self {
        Self {
            worlds: BTreeMap::new(),
            capacity: capacity.max(1),
        }
    }
    fn insert(&mut self, world: World, saved_revision: u64, now: u64) -> ComfortResult<()> {
        if self.worlds.contains_key(world.id()) {
            return Err(ComfortError::conflict(format!(
                "world {} is loaded",
                world.id()
            )));
        }
        if self.worlds.len() >= self.capacity {
            return Err(ComfortError::overloaded("too many loaded worlds"));
        }
        self.worlds.insert(
            world.id().clone(),
            Loaded {
                world,
                last_used: now,
                saved_revision,
            },
        );
        Ok(())
    }
    /// Adds a world that has never been stored.
    pub fn create(&mut self, world: World, now: u64) -> ComfortResult<()> {
        self.insert(world, 0, now)
    }
    /// Adds a world read from storage.
    pub fn load(&mut self, id: &WorldId, snapshot: &[u8], now: u64) -> ComfortResult<()> {
        let world = World::from_snapshot(snapshot)?;
        if world.id() != id {
            return Err(ComfortError::storage("snapshot belongs to another world"));
        }
        let revision = world.revision();
        self.insert(world, revision, now)
    }
    pub fn get(&self, id: &WorldId) -> Option<&World> {
        self.worlds.get(id).map(|l| &l.world)
    }
    /// Marks the world as in use.
    pub fn get_mut(&mut self, id: &WorldId, now: u64) -> Option<&mut World> {
        self.worlds.get_mut(id).map(|l| {
            l.last_used = now;
            &mut l.world
        })
    }
    pub fn ids(&self) -> impl Iterator<Item = &WorldId> {
        self.worlds.keys()
    }
    /// Worlds whose changes have not been stored.
    pub fn unsaved(&self) -> impl Iterator<Item = &World> {
        self.worlds
            .values()
            .filter(|l| l.world.revision() != l.saved_revision)
            .map(|l| &l.world)
    }
    /// Reports that a full snapshot of `revision` is durable.
    pub fn saved(&mut self, id: &WorldId, revision: u64) -> ComfortResult<()> {
        let l = self
            .worlds
            .get_mut(id)
            .ok_or_else(|| ComfortError::not_found("world"))?;
        if revision > l.world.revision() {
            return Err(ComfortError::validation("revision has not happened yet"));
        }
        l.saved_revision = l.saved_revision.max(revision);
        // Changes made while the save was running remain dirty.
        if revision == l.world.revision() {
            l.world.mark_saved();
        }
        Ok(())
    }
    /// Removes a world without unsaved changes.
    pub fn unload(&mut self, id: &WorldId) -> ComfortResult<World> {
        let l = self
            .worlds
            .get(id)
            .ok_or_else(|| ComfortError::not_found("world"))?;
        if l.world.revision() != l.saved_revision {
            return Err(ComfortError::conflict("world has unsaved changes"));
        }
        Ok(self.worlds.remove(id).expect("present").world)
    }
    /// Saved worlds that nobody used for `idle_ms`.
    pub fn idle(&self, now: u64, idle_ms: u64) -> Vec<WorldId> {
        self.worlds
            .iter()
            .filter(|(_, l)| {
                l.world.revision() == l.saved_revision && now.saturating_sub(l.last_used) >= idle_ms
            })
            .map(|(id, _)| id.clone())
            .collect()
    }
}
