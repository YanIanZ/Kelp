//! Items lying in a world. They are stored in a container of kind
//! [`World`](crate::inventory::ContainerKind::World), one per slot, so that
//! dropping and picking up are ordinary item movements and totals always agree.
use crate::base::{AccountId, ComfortError, ComfortResult, ContainerId, TileRect, Vec2};
use crate::economy::Economy;
use crate::inventory::InventoryTransaction;
use crate::items::ItemCatalog;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundItem {
    pub at: Vec2,
    /// Only this account may pick it up before `private_until`.
    pub reserved_for: Option<AccountId>,
    pub private_until: u64,
    pub expires_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GroundRules {
    pub lifetime_ms: u64,
    /// How long only the player who dropped an item may take it.
    pub private_ms: u64,
    /// Drops this close to an equal stack join it.
    pub merge_radius: f32,
    pub pickup_radius: f32,
}
impl Default for GroundRules {
    fn default() -> Self {
        Self {
            lifetime_ms: 600_000,
            private_ms: 0,
            merge_radius: 1.0,
            pickup_radius: 1.5,
        }
    }
}

/// Where the items of one world's ground container lie.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundItems {
    container: ContainerId,
    rules: GroundRules,
    items: BTreeMap<usize, GroundItem>,
}

/// Item movement and the matching change of positions. Commit `items` with
/// [`Economy::prepare_items`], then pass `change` to [`GroundItems::apply`].
#[derive(Debug)]
pub struct GroundMove {
    pub items: InventoryTransaction,
    pub change: GroundChange,
}
#[derive(Clone, Debug, PartialEq)]
pub enum GroundChange {
    Placed(usize, GroundItem),
    /// The slot is now empty.
    Taken(usize),
    /// Part of the stack is still there.
    Reduced(usize),
}

impl GroundItems {
    pub fn new(container: ContainerId, rules: GroundRules) -> ComfortResult<Self> {
        let radii = [rules.merge_radius, rules.pickup_radius];
        if !radii.iter().all(|r| (0.0..=16.0).contains(r)) || rules.lifetime_ms == 0 {
            return Err(ComfortError::config("ground item rules out of range"));
        }
        Ok(Self {
            container,
            rules,
            items: BTreeMap::new(),
        })
    }
    pub fn container(&self) -> ContainerId {
        self.container
    }
    pub fn iter(&self) -> impl Iterator<Item = (usize, &GroundItem)> {
        self.items.iter().map(|(slot, i)| (*slot, i))
    }
    pub fn get(&self, slot: usize) -> Option<&GroundItem> {
        self.items.get(&slot)
    }
    /// Items within reach of a player, nearest first.
    pub fn within_reach(&self, account: AccountId, from: Vec2, now: u64) -> Vec<usize> {
        let mut found: Vec<_> = self
            .items
            .iter()
            .filter(|(_, i)| i.open_to(account, now))
            .map(|(slot, i)| (i.at.distance(from), *slot))
            .filter(|(d, _)| *d <= self.rules.pickup_radius)
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found.into_iter().map(|(_, slot)| slot).collect()
    }
    /// Items in an area of tiles, for replication.
    pub fn in_area(&self, area: TileRect) -> impl Iterator<Item = (usize, &GroundItem)> {
        self.iter().filter(move |(_, i)| area.contains(i.at.tile()))
    }

    /// Drops part of a slot at a position.
    pub fn drop_item(
        &self,
        economy: &Economy,
        catalog: &ItemCatalog,
        (account, bag, slot): (AccountId, ContainerId, usize),
        count: u32,
        at: Vec2,
        now: u64,
    ) -> ComfortResult<GroundMove> {
        if !at.is_finite() {
            return Err(ComfortError::validation("position must be finite"));
        }
        let all = economy.containers();
        let source = all.get(bag)?;
        if source.owner() != Some(account) {
            return Err(ComfortError::forbidden("not your container"));
        }
        let stack = source
            .slots()
            .get(slot)
            .and_then(Option::as_ref)
            .ok_or_else(|| ComfortError::not_found("slot is empty"))?;
        let ground = all.get(self.container)?.slots();
        let private = self.rules.private_ms > 0;
        let room = |target: usize| {
            let there = ground.get(target).and_then(Option::as_ref)?;
            let max = u32::from(catalog.get(there.item)?.max_stack);
            (there.item == stack.item
                && there.meta == stack.meta
                && count <= max.saturating_sub(there.count))
            .then_some(target)
        };
        // Joining a private drop to someone else's stack would change who may
        // take it, so only public drops merge.
        let near = self
            .items
            .iter()
            .filter(|(_, i)| {
                !private && now >= i.private_until && i.at.distance(at) <= self.rules.merge_radius
            })
            .find_map(|(target, i)| Some((room(*target)?, i.at)));
        let (target, at) = match near {
            Some(found) => found,
            None => {
                let empty = ground.iter().position(Option::is_none);
                let empty = empty
                    .ok_or_else(|| ComfortError::limit_exceeded("too many items on the ground"))?;
                (empty, at)
            }
        };
        let mut items = economy.containers().begin();
        items.move_item(
            all,
            catalog,
            (bag, slot),
            self.container,
            Some(target),
            count,
        )?;
        Ok(GroundMove {
            items,
            change: GroundChange::Placed(
                target,
                GroundItem {
                    at,
                    reserved_for: private.then_some(account),
                    private_until: now.saturating_add(self.rules.private_ms),
                    expires_at: now.saturating_add(self.rules.lifetime_ms),
                },
            ),
        })
    }

    /// Takes as much of a ground item as fits. `from` is the server's position
    /// of the player, never one sent by a client.
    pub fn pick_up(
        &self,
        economy: &Economy,
        catalog: &ItemCatalog,
        (account, bag): (AccountId, ContainerId),
        slot: usize,
        from: Vec2,
        now: u64,
    ) -> ComfortResult<GroundMove> {
        let item = self
            .items
            .get(&slot)
            .ok_or_else(|| ComfortError::not_found("nothing here"))?;
        if !item.open_to(account, now) {
            return Err(ComfortError::forbidden("this belongs to someone else"));
        }
        // Written so that a position that is not a number is out of reach.
        let near = item.at.distance(from) <= self.rules.pickup_radius;
        if !near {
            return Err(ComfortError::forbidden("out of reach"));
        }
        let all = economy.containers();
        let target = all.get(bag)?;
        if target.owner() != Some(account) {
            return Err(ComfortError::forbidden("not your container"));
        }
        let stack = all
            .get(self.container)?
            .slots()
            .get(slot)
            .and_then(Option::as_ref)
            .ok_or_else(|| ComfortError::not_found("nothing here"))?;
        let fits = |n: u32| {
            let mut part = stack.clone();
            part.count = n;
            n == 0 || target.can_add(catalog, &part)
        };
        // Largest amount that fits. Fitting is monotonic, so halving works.
        let (mut low, mut high) = (0, stack.count);
        while low < high {
            let middle = high - (high - low) / 2;
            if fits(middle) {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        if low == 0 {
            return Err(ComfortError::limit_exceeded("not enough space"));
        }
        let mut items = all.begin();
        items.move_item(all, catalog, (self.container, slot), bag, None, low)?;
        Ok(GroundMove {
            items,
            change: if low == stack.count {
                GroundChange::Taken(slot)
            } else {
                GroundChange::Reduced(slot)
            },
        })
    }

    /// Records a committed movement.
    pub fn apply(&mut self, change: GroundChange) {
        match change {
            GroundChange::Placed(slot, item) => {
                self.items.insert(slot, item);
            }
            GroundChange::Taken(slot) => {
                self.items.remove(&slot);
            }
            GroundChange::Reduced(_) => {}
        }
    }
    /// Slots whose time is up. Pass at most 64 at once to
    /// [`Economy::prepare_disposal`], then apply [`GroundChange::Taken`].
    pub fn expired(&self, now: u64) -> Vec<usize> {
        self.iter()
            .filter(|(_, i)| now >= i.expires_at)
            .map(|(slot, _)| slot)
            .collect()
    }
    /// Call after loading. Positions are saved less often than items, so stacks
    /// without a position are placed at `fallback` and positions without a stack
    /// are forgotten. Returns how many were corrected.
    pub fn reconcile(
        &mut self,
        economy: &Economy,
        fallback: Vec2,
        now: u64,
    ) -> ComfortResult<usize> {
        let slots = economy.containers().get(self.container)?.slots();
        let before = self.items.len();
        self.items
            .retain(|slot, _| slots.get(*slot).is_some_and(Option::is_some));
        let mut corrected = before - self.items.len();
        for (slot, _) in slots.iter().enumerate().filter(|(_, s)| s.is_some()) {
            self.items.entry(slot).or_insert_with(|| {
                corrected += 1;
                GroundItem {
                    at: fallback,
                    reserved_for: None,
                    private_until: 0,
                    expires_at: now.saturating_add(self.rules.lifetime_ms),
                }
            });
        }
        Ok(corrected)
    }
}

impl GroundItem {
    fn open_to(&self, account: AccountId, now: u64) -> bool {
        now >= self.private_until || self.reserved_for.is_none_or(|a| a == account)
    }
}
