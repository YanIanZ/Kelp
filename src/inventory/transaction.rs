use super::container::*;
use crate::base::{AccountId, ComfortError, ComfortResult, ContainerId, ItemId};
use crate::items::ItemCatalog;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Every loaded container.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Containers {
    by_id: BTreeMap<ContainerId, Container>,
    next: u64,
}

impl Containers {
    /// Registers a new container built with a fresh ID.
    pub fn create(
        &mut self,
        build: impl FnOnce(ContainerId) -> ComfortResult<Container>,
    ) -> ComfortResult<ContainerId> {
        let container = self.build(build)?;
        let id = container.id;
        self.put(container);
        Ok(id)
    }
    /// Validates a new container without registering it.
    pub(crate) fn build(
        &self,
        build: impl FnOnce(ContainerId) -> ComfortResult<Container>,
    ) -> ComfortResult<Container> {
        let id = ContainerId::new(self.next + 1)
            .ok_or_else(|| ComfortError::internal("container ID"))?;
        let container = build(id)?;
        if container.id != id || container.stacks().next().is_some() {
            return Err(ComfortError::validation(
                "new container must be empty and use its ID",
            ));
        }
        Ok(container)
    }
    /// Inserts or replaces a container that has already been validated.
    pub(crate) fn put(&mut self, container: Container) {
        self.next = self.next.max(container.id.get());
        self.by_id.insert(container.id, container);
    }
    /// Removes an empty container.
    pub fn delete(&mut self, id: ContainerId) -> ComfortResult<()> {
        if self.get(id)?.stacks().next().is_some() {
            return Err(ComfortError::conflict("container is not empty"));
        }
        self.by_id.remove(&id);
        Ok(())
    }
    pub fn get(&self, id: ContainerId) -> ComfortResult<&Container> {
        self.by_id
            .get(&id)
            .ok_or_else(|| ComfortError::not_found(format!("unknown {id}")))
    }
    pub fn iter(&self) -> impl Iterator<Item = &Container> {
        self.by_id.values()
    }
    pub fn owned_by(&self, owner: AccountId) -> impl Iterator<Item = &Container> {
        self.iter().filter(move |c| c.owner == Some(owner))
    }
    /// Call after deserializing.
    pub fn validate(&self, catalog: &ItemCatalog) -> ComfortResult<()> {
        self.by_id.iter().try_for_each(|(id, c)| {
            if *id != c.id || id.get() > self.next {
                return Err(ComfortError::storage("container index is inconsistent"));
            }
            c.validate(catalog)
        })
    }

    pub fn begin(&self) -> InventoryTransaction {
        InventoryTransaction::default()
    }

    /// Publishes all staged containers, or none if any changed since it was read.
    pub fn commit(&mut self, tx: InventoryTransaction) -> ComfortResult<()> {
        self.check(&tx)?;
        for container in tx.staged.into_values() {
            self.put(container.bumped());
        }
        Ok(())
    }
    pub(crate) fn check(&self, tx: &InventoryTransaction) -> ComfortResult<()> {
        for (id, staged) in &tx.staged {
            if self.get(*id)?.revision != staged.revision {
                return Err(ComfortError::conflict("inventory changed, try again"));
            }
        }
        Ok(())
    }
}

/// Staged changes. Dropping the value rolls everything back. An operation that
/// returns an error leaves the staged state as it was before that operation.
#[derive(Clone, Debug, Default)]
pub struct InventoryTransaction {
    staged: BTreeMap<ContainerId, Container>,
    /// Net items created (positive) or destroyed (negative).
    net: BTreeMap<ItemId, i64>,
}

impl InventoryTransaction {
    /// Staged view of a container.
    pub fn view<'a>(
        &'a self,
        all: &'a Containers,
        id: ContainerId,
    ) -> ComfortResult<&'a Container> {
        self.staged.get(&id).map_or_else(|| all.get(id), Ok)
    }
    /// Staged containers, for saving before [`Containers::commit`].
    pub fn changes(&self) -> impl Iterator<Item = &Container> {
        self.staged.values()
    }
    pub fn net(&self) -> &BTreeMap<ItemId, i64> {
        &self.net
    }

    /// Runs `edit` on copies and keeps them only if it succeeds.
    fn edit<const N: usize, T>(
        &mut self,
        all: &Containers,
        ids: [ContainerId; N],
        edit: impl FnOnce([&mut Container; N]) -> ComfortResult<T>,
    ) -> ComfortResult<T> {
        let mut copies = Vec::with_capacity(N);
        for id in ids {
            copies.push(self.view(all, id)?.clone());
        }
        let mut refs = copies.iter_mut();
        let result = edit(std::array::from_fn(|_| {
            refs.next().expect("one copy per ID")
        }))?;
        self.staged.extend(copies.into_iter().map(|c| (c.id, c)));
        Ok(result)
    }
    fn account(&mut self, item: ItemId, change: i64) {
        *self.net.entry(item).or_default() += change;
    }

    /// Creates items. Only for rewards, harvests and other intended sources.
    pub fn add(
        &mut self,
        all: &Containers,
        catalog: &ItemCatalog,
        to: ContainerId,
        stack: ItemStack,
    ) -> ComfortResult<()> {
        let (item, count) = (stack.item, i64::from(stack.count));
        self.edit(all, [to], |[c]| c.insert(catalog, stack))?;
        self.account(item, count);
        Ok(())
    }
    /// [`Self::add`] into one slot, which is empty or holds the same.
    pub fn add_to_slot(
        &mut self,
        all: &Containers,
        catalog: &ItemCatalog,
        (to, slot): (ContainerId, usize),
        stack: ItemStack,
    ) -> ComfortResult<()> {
        let (item, count) = (stack.item, i64::from(stack.count));
        if count == 0 {
            return Err(ComfortError::validation("quantity must be positive"));
        }
        self.edit(all, [to], |[c]| c.put_slot(catalog, slot, stack))?;
        self.account(item, count);
        Ok(())
    }
    /// Adds empty slots. Filters stay with the slots they were made for.
    pub fn grow(&mut self, all: &Containers, id: ContainerId, slots: usize) -> ComfortResult<()> {
        self.edit(all, [id], |[c]| {
            if !(c.slots.len()..=Container::MAX_SLOTS).contains(&slots) {
                return Err(ComfortError::validation("containers only grow, up to 1024"));
            }
            c.slots.resize(slots, None);
            if !c.filters.is_empty() {
                c.filters.resize(slots, None);
            }
            Ok(())
        })
    }
    /// Destroys items and returns what they were.
    pub fn remove(
        &mut self,
        all: &Containers,
        from: ContainerId,
        item: ItemId,
        count: u32,
    ) -> ComfortResult<Vec<ItemStack>> {
        let taken = self.edit(all, [from], |[c]| c.extract(item, count))?;
        self.account(item, -i64::from(count));
        Ok(taken)
    }
    /// Destroys the contents of one slot and returns them.
    pub fn clear_slot(
        &mut self,
        all: &Containers,
        from: ContainerId,
        slot: usize,
    ) -> ComfortResult<ItemStack> {
        let taken = self.edit(all, [from], |[c]| {
            let count = c.slots.get(slot).and_then(Option::as_ref);
            let count = count.map_or(0, |s| s.count);
            c.take_slot(slot, count)
        })?;
        self.account(taken.item, -i64::from(taken.count));
        Ok(taken)
    }
    /// Moves any stacks of `item`. Ownership changes require a tradable item.
    pub fn transfer(
        &mut self,
        all: &Containers,
        catalog: &ItemCatalog,
        from: ContainerId,
        to: ContainerId,
        item: ItemId,
        count: u32,
    ) -> ComfortResult<()> {
        if from == to {
            return Err(ComfortError::validation("source and target are the same"));
        }
        self.edit(all, [from, to], |[a, b]| {
            tradable(catalog, a, b, item)?;
            a.extract(item, count)?
                .into_iter()
                .try_for_each(|s| b.insert(catalog, s))
        })
    }
    /// Moves part of one slot to a chosen slot, or to any with `to_slot: None`.
    #[allow(clippy::too_many_arguments)]
    pub fn move_item(
        &mut self,
        all: &Containers,
        catalog: &ItemCatalog,
        from: (ContainerId, usize),
        to: ContainerId,
        to_slot: Option<usize>,
        count: u32,
    ) -> ComfortResult<()> {
        let put = |c: &mut Container, stack| match to_slot {
            Some(slot) => c.put_slot(catalog, slot, stack),
            None => c.insert(catalog, stack),
        };
        if from.0 == to {
            return self.edit(all, [to], |[c]| {
                // Rearranging must not be blocked by, or break, reservations.
                let reserved = std::mem::take(&mut c.reserved);
                let stack = c.take_slot(from.1, count)?;
                put(c, stack)?;
                c.reserved = reserved;
                Ok(())
            });
        }
        self.edit(all, [from.0, to], |[a, b]| {
            let stack = a.take_slot(from.1, count)?;
            tradable(catalog, a, b, stack.item)?;
            put(b, stack)
        })
    }
    /// Splits part of a stack into an empty slot.
    pub fn split(
        &mut self,
        all: &Containers,
        catalog: &ItemCatalog,
        container: ContainerId,
        slot: usize,
        empty: usize,
        count: u32,
    ) -> ComfortResult<()> {
        let view = self.view(all, container)?;
        if !matches!(view.slots.get(empty), Some(None)) {
            return Err(ComfortError::conflict("target slot is not empty"));
        }
        self.move_item(
            all,
            catalog,
            (container, slot),
            container,
            Some(empty),
            count,
        )
    }
    /// Merges a whole stack into a matching one.
    pub fn merge(
        &mut self,
        all: &Containers,
        catalog: &ItemCatalog,
        container: ContainerId,
        from: usize,
        into: usize,
    ) -> ComfortResult<()> {
        let slots = &self.view(all, container)?.slots;
        let (Some(Some(a)), Some(Some(_))) = (slots.get(from), slots.get(into)) else {
            return Err(ComfortError::not_found("slot is empty"));
        };
        let count = a.count;
        if from == into {
            return Err(ComfortError::validation("cannot merge a slot into itself"));
        }
        self.move_item(
            all,
            catalog,
            (container, from),
            container,
            Some(into),
            count,
        )
    }
    /// Exchanges the contents of two slots.
    pub fn swap(
        &mut self,
        all: &Containers,
        catalog: &ItemCatalog,
        container: ContainerId,
        a: usize,
        b: usize,
    ) -> ComfortResult<()> {
        self.edit(all, [container], |[c]| {
            if a >= c.slots.len() || b >= c.slots.len() {
                return Err(ComfortError::validation("no such slot"));
            }
            c.slots.swap(a, b);
            c.validate(catalog)
                .map_err(|_| ComfortError::validation("item does not fit this slot"))
        })
    }
    pub fn sort(
        &mut self,
        all: &Containers,
        catalog: &ItemCatalog,
        container: ContainerId,
    ) -> ComfortResult<()> {
        self.edit(all, [container], |[c]| c.sort(catalog))
    }

    /// Promises items without moving them. Reserved items cannot be removed.
    pub fn reserve(
        &mut self,
        all: &Containers,
        container: ContainerId,
        item: ItemId,
        count: u32,
    ) -> ComfortResult<u64> {
        self.edit(all, [container], |[c]| {
            if count == 0 || !c.contains(item, count) {
                return Err(ComfortError::conflict("not enough items"));
            }
            let id = c.reserved.keys().next_back().map_or(1, |k| k + 1);
            c.reserved.insert(id, (item, count));
            Ok(id)
        })
    }
    pub fn release(
        &mut self,
        all: &Containers,
        container: ContainerId,
        reservation: u64,
    ) -> ComfortResult<(ItemId, u32)> {
        self.edit(all, [container], |[c]| {
            c.reserved
                .remove(&reservation)
                .ok_or_else(|| ComfortError::not_found("reservation"))
        })
    }
    /// Destroys the reserved items.
    pub fn consume(
        &mut self,
        all: &Containers,
        container: ContainerId,
        reservation: u64,
    ) -> ComfortResult<()> {
        let (item, count) = self.edit(all, [container], |[c]| {
            let (item, count) = c
                .reserved
                .remove(&reservation)
                .ok_or_else(|| ComfortError::not_found("reservation"))?;
            c.extract(item, count)?;
            Ok((item, count))
        })?;
        self.account(item, -i64::from(count));
        Ok(())
    }

    /// Wears the item in `slot`, returning what was worn there to the backpack.
    pub fn equip(
        &mut self,
        all: &Containers,
        catalog: &ItemCatalog,
        backpack: ContainerId,
        slot: usize,
        equipment: ContainerId,
    ) -> ComfortResult<()> {
        if backpack == equipment {
            return Err(ComfortError::validation("source and target are the same"));
        }
        self.edit(all, [backpack, equipment], |[bag, worn]| {
            let stack = bag.take_slot(slot, 1)?;
            tradable(catalog, bag, worn, stack.item)?;
            let position = catalog
                .require(stack.item)?
                .equip
                .and_then(|e| {
                    worn.filters
                        .iter()
                        .position(|f| *f == Some(SlotFilter::Equip(e)))
                })
                .ok_or_else(|| ComfortError::validation("item cannot be worn"))?;
            if worn.slots[position].is_some() {
                let old = worn.take_slot(position, 1)?;
                bag.insert(catalog, old)?;
            }
            worn.put_slot(catalog, position, stack)
        })
    }
    pub fn unequip(
        &mut self,
        all: &Containers,
        catalog: &ItemCatalog,
        equipment: ContainerId,
        slot: usize,
        backpack: ContainerId,
    ) -> ComfortResult<()> {
        self.move_item(all, catalog, (equipment, slot), backpack, None, 1)
    }
}

/// Untradable items may only move between containers with the same owner.
fn tradable(
    catalog: &ItemCatalog,
    from: &Container,
    to: &Container,
    item: ItemId,
) -> ComfortResult<()> {
    if from.owner == to.owner || catalog.require(item)?.tradable {
        Ok(())
    } else {
        Err(ComfortError::forbidden("item cannot be traded"))
    }
}
