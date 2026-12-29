use crate::base::geometry::Bounds;
use crate::base::{
    AccountId, ComfortError, ComfortResult, DefId, EntityId, PlayerId, TileRect, Vec2,
};
use comfort::engine::world::SpatialInterestGrid;
use comfort::prelude::Aabb2D;

/// Edge length of a spatial index cell. Queries up to this radius use the index.
const CELL: u16 = 8;

/// NPC, dropped item, projectile or anything else with a position. `T` holds the
/// game-specific part.
#[derive(Clone, Debug, PartialEq)]
pub struct Entity<T> {
    pub kind: DefId,
    pub owner: Option<AccountId>,
    pub body: Aabb2D,
    pub velocity: Vec2,
    pub data: T,
}

struct Slot<T> {
    generation: u32,
    entity: Option<Entity<T>>,
}

/// Entities of one world.
///
/// The spatial index is Comfort's, which is keyed by `PlayerId`. Slot numbers are
/// converted at this boundary only, until Comfort offers a generic key.
pub struct Entities<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
    index: SpatialInterestGrid,
    capacity: usize,
}

fn key(index: u32) -> PlayerId {
    PlayerId::from_raw_unchecked(u64::from(index) + 1)
}

impl<T> Entities<T> {
    pub fn new(capacity: usize) -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            index: SpatialInterestGrid::new(CELL, 1),
            capacity,
        }
    }
    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn spawn(&mut self, entity: Entity<T>) -> ComfortResult<EntityId> {
        if self.len() >= self.capacity {
            return Err(ComfortError::limit_exceeded("too many entities"));
        }
        let index = match self.free.pop() {
            Some(i) => i,
            None => {
                self.slots.push(Slot {
                    generation: 1,
                    entity: None,
                });
                self.slots.len() as u32 - 1
            }
        };
        let center = entity.body.center();
        self.index.upsert_player(key(index), center.x, center.y);
        let slot = &mut self.slots[index as usize];
        slot.entity = Some(entity);
        Ok(EntityId {
            index,
            generation: slot.generation,
        })
    }
    pub fn remove(&mut self, id: EntityId) -> Option<Entity<T>> {
        let slot = self
            .slots
            .get_mut(id.index as usize)
            .filter(|s| s.generation == id.generation)?;
        let entity = slot.entity.take()?;
        self.index.remove_player(key(id.index));
        // A slot whose generations are used up is retired instead of reused.
        if let Some(next) = slot.generation.checked_add(1) {
            slot.generation = next;
            self.free.push(id.index);
        }
        Some(entity)
    }
    pub fn get(&self, id: EntityId) -> Option<&Entity<T>> {
        self.slots
            .get(id.index as usize)
            .filter(|s| s.generation == id.generation)?
            .entity
            .as_ref()
    }
    /// Edits an entity and updates the spatial index.
    pub fn update<R>(
        &mut self,
        id: EntityId,
        edit: impl FnOnce(&mut Entity<T>) -> R,
    ) -> ComfortResult<R> {
        let entity = self
            .slots
            .get_mut(id.index as usize)
            .filter(|s| s.generation == id.generation)
            .and_then(|s| s.entity.as_mut())
            .ok_or_else(|| ComfortError::not_found("entity no longer exists"))?;
        let old = entity.body;
        let result = edit(entity);
        if !entity.body.center().is_finite() {
            entity.body = old;
            return Err(ComfortError::validation("entity position must be finite"));
        }
        let center = entity.body.center();
        self.index.upsert_player(key(id.index), center.x, center.y);
        Ok(result)
    }
    /// In slot order, which is deterministic.
    pub fn iter(&self) -> impl Iterator<Item = (EntityId, &Entity<T>)> {
        self.slots.iter().enumerate().filter_map(|(i, s)| {
            let id = EntityId {
                index: i as u32,
                generation: s.generation,
            };
            Some((id, s.entity.as_ref()?))
        })
    }
    /// Entities whose center lies within `radius`, nearest first.
    pub fn nearby(&self, center: Vec2, radius: f32) -> Vec<(EntityId, &Entity<T>)> {
        let mut found: Vec<_> = if radius <= f32::from(CELL) {
            let candidates = self.index.query_observers(center.x, center.y);
            candidates
                .into_iter()
                .filter_map(|k| {
                    let index = (k.get() - 1) as u32;
                    let slot = &self.slots[index as usize];
                    Some((
                        EntityId {
                            index,
                            generation: slot.generation,
                        },
                        slot.entity.as_ref()?,
                    ))
                })
                .collect()
        } else {
            self.iter().collect()
        };
        let distance = |e: &Entity<T>| e.body.center().distance(center);
        found.retain(|(_, e)| distance(e) <= radius);
        found.sort_by(|(a, x), (b, y)| distance(x).total_cmp(&distance(y)).then(a.cmp(b)));
        found
    }
    /// Entities whose bodies overlap an area of tiles.
    pub fn in_area(&self, area: TileRect) -> impl Iterator<Item = (EntityId, &Entity<T>)> {
        self.iter()
            .filter(move |(_, e)| e.body.tiles().intersects(&area))
    }
    /// Entities whose bodies overlap `body`.
    pub fn colliding(&self, body: Aabb2D) -> impl Iterator<Item = (EntityId, &Entity<T>)> {
        self.iter().filter(move |(_, e)| e.body.overlaps(&body))
    }
}
