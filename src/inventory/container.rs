use crate::base::{AccountId, ComfortError, ComfortResult, ContainerId, ItemId};
use crate::items::{EquipSlot, ItemCatalog, ItemCategory, ItemDefinition};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Properties of individual items. Stacks merge only if these are equal.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ItemMeta {
    pub uses_left: Option<u32>,
    /// Item may not move to a container owned by anyone else.
    pub bound_to: Option<AccountId>,
    pub label: Option<String>,
    pub custom: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemStack {
    pub item: ItemId,
    pub count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Box<ItemMeta>>,
}

impl ItemStack {
    pub fn new(item: ItemId, count: u32) -> Self {
        Self {
            item,
            count,
            meta: None,
        }
    }
    pub fn with_meta(mut self, meta: ItemMeta) -> Self {
        self.meta = (meta != ItemMeta::default()).then(|| Box::new(meta));
        self
    }
    fn matches(&self, other: &Self) -> bool {
        self.item == other.item && self.meta == other.meta
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainerKind {
    Backpack,
    Equipment,
    Storage,
    Chest,
    Temporary,
    Escrow,
    Mail,
    Reward,
    World,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotFilter {
    Equip(EquipSlot),
    Category(ItemCategory),
}

impl SlotFilter {
    fn accepts(self, item: &ItemDefinition) -> bool {
        match self {
            Self::Equip(slot) => item.equip == Some(slot),
            Self::Category(category) => item.category == category,
        }
    }
}

/// Read access is public. Mutation happens inside a transaction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Container {
    pub(super) id: ContainerId,
    pub(super) kind: ContainerKind,
    pub(super) owner: Option<AccountId>,
    pub(super) revision: u64,
    pub(super) slots: Vec<Option<ItemStack>>,
    /// Empty, or one entry per slot.
    pub(super) filters: Vec<Option<SlotFilter>>,
    /// Quantities promised elsewhere, by reservation number.
    pub(super) reserved: BTreeMap<u64, (ItemId, u32)>,
}

impl Container {
    pub const MAX_SLOTS: usize = 1024;

    pub fn new(id: ContainerId, kind: ContainerKind, slots: usize) -> ComfortResult<Self> {
        if !(1..=Self::MAX_SLOTS).contains(&slots) {
            return Err(ComfortError::validation(
                "container must have 1 to 1024 slots",
            ));
        }
        Ok(Self {
            id,
            kind,
            owner: None,
            revision: 0,
            slots: vec![None; slots],
            filters: Vec::new(),
            reserved: BTreeMap::new(),
        })
    }
    /// One slot per equipment position, in [`EquipSlot::ALL`] order.
    pub fn equipment(id: ContainerId, owner: AccountId) -> Self {
        Self {
            id,
            kind: ContainerKind::Equipment,
            owner: Some(owner),
            revision: 0,
            slots: vec![None; EquipSlot::ALL.len()],
            filters: EquipSlot::ALL.map(|s| Some(SlotFilter::Equip(s))).into(),
            reserved: BTreeMap::new(),
        }
    }
    pub fn owned_by(mut self, owner: AccountId) -> Self {
        self.owner = Some(owner);
        self
    }
    pub fn filter_all(mut self, filter: SlotFilter) -> Self {
        self.filters = vec![Some(filter); self.slots.len()];
        self
    }

    pub(crate) fn bumped(mut self) -> Self {
        self.revision += 1;
        self
    }

    pub fn id(&self) -> ContainerId {
        self.id
    }
    pub fn kind(&self) -> ContainerKind {
        self.kind
    }
    pub fn owner(&self) -> Option<AccountId> {
        self.owner
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn slots(&self) -> &[Option<ItemStack>] {
        &self.slots
    }
    pub fn count(&self, item: ItemId) -> u64 {
        self.stacks()
            .filter(|s| s.item == item)
            .map(|s| u64::from(s.count))
            .sum()
    }
    /// Count minus reservations.
    pub fn available(&self, item: ItemId) -> u64 {
        let reserved: u64 = self
            .reserved
            .values()
            .filter(|r| r.0 == item)
            .map(|r| u64::from(r.1))
            .sum();
        self.count(item).saturating_sub(reserved)
    }
    pub fn contains(&self, item: ItemId, count: u32) -> bool {
        self.available(item) >= u64::from(count)
    }
    pub fn find(&self, item: ItemId) -> Option<usize> {
        self.slots
            .iter()
            .position(|s| s.as_ref().is_some_and(|s| s.item == item))
    }
    pub fn stacks(&self) -> impl Iterator<Item = &ItemStack> {
        self.slots.iter().flatten()
    }
    pub fn free_slots(&self) -> usize {
        self.slots.iter().filter(|s| s.is_none()).count()
    }
    /// Whether the whole stack would fit.
    pub fn can_add(&self, catalog: &ItemCatalog, stack: &ItemStack) -> bool {
        self.clone().insert(catalog, stack.clone()).is_ok()
    }

    fn accepts(&self, slot: usize, item: &ItemDefinition) -> bool {
        self.filters
            .get(slot)
            .copied()
            .flatten()
            .is_none_or(|f| f.accepts(item))
    }

    /// Verifies a container loaded from storage.
    pub(super) fn validate(&self, catalog: &ItemCatalog) -> ComfortResult<()> {
        let bad = |why: &str| Err(ComfortError::storage(format!("{}: {why}", self.id)));
        if !(1..=Self::MAX_SLOTS).contains(&self.slots.len())
            || !(self.filters.is_empty() || self.filters.len() == self.slots.len())
        {
            return bad("invalid slot layout");
        }
        for (slot, stack) in self.slots.iter().enumerate() {
            let Some(stack) = stack else { continue };
            let item = catalog.require(stack.item)?;
            if stack.count == 0
                || stack.count > u32::from(item.max_stack)
                || !self.accepts(slot, item)
            {
                return bad("invalid stack");
            }
        }
        if self.reserved.values().any(|(item, _)| {
            let total: u64 = self
                .reserved
                .values()
                .filter(|r| r.0 == *item)
                .map(|r| u64::from(r.1))
                .sum();
            total > self.count(*item)
        }) {
            return bad("reservation exceeds contents");
        }
        Ok(())
    }

    /// Fills matching stacks in slot order, then empty slots. All or nothing.
    pub(super) fn insert(&mut self, catalog: &ItemCatalog, stack: ItemStack) -> ComfortResult<()> {
        let item = catalog.require(stack.item)?;
        if stack.count == 0 {
            return Err(ComfortError::validation("quantity must be positive"));
        }
        let bound = stack.meta.as_ref().and_then(|m| m.bound_to);
        if bound.is_some() && bound != self.owner {
            return Err(ComfortError::forbidden("item is bound to another player"));
        }
        let max = u32::from(item.max_stack);
        let mut left = stack.count;
        let mut plan = Vec::new();
        for pass_empty in [false, true] {
            for (i, slot) in self.slots.iter().enumerate() {
                if left == 0 {
                    break;
                }
                let room = match slot {
                    Some(s) if !pass_empty && s.matches(&stack) => max.saturating_sub(s.count),
                    None if pass_empty && self.accepts(i, item) => max,
                    _ => 0,
                };
                if room > 0 {
                    plan.push((i, room.min(left)));
                    left -= room.min(left);
                }
            }
        }
        if left > 0 {
            return Err(ComfortError::limit_exceeded("not enough space"));
        }
        for (i, n) in plan {
            match &mut self.slots[i] {
                Some(s) => s.count += n,
                empty => {
                    *empty = Some(ItemStack {
                        count: n,
                        ..stack.clone()
                    })
                }
            }
        }
        Ok(())
    }

    /// Takes from the last stacks first, so that early slots stay stable.
    pub(super) fn extract(&mut self, item: ItemId, count: u32) -> ComfortResult<Vec<ItemStack>> {
        if count == 0 {
            return Err(ComfortError::validation("quantity must be positive"));
        }
        if !self.contains(item, count) {
            return Err(ComfortError::conflict("not enough items"));
        }
        let mut left = count;
        let mut taken: Vec<ItemStack> = Vec::new();
        for slot in self.slots.iter_mut().rev() {
            let Some(stack) = slot.as_mut().filter(|s| s.item == item) else {
                continue;
            };
            let n = stack.count.min(left);
            match taken.iter_mut().find(|t| t.matches(stack)) {
                Some(t) => t.count += n,
                None => taken.push(ItemStack {
                    count: n,
                    ..stack.clone()
                }),
            }
            stack.count -= n;
            left -= n;
            if stack.count == 0 {
                *slot = None;
            }
            if left == 0 {
                break;
            }
        }
        Ok(taken)
    }

    pub(super) fn take_slot(&mut self, slot: usize, count: u32) -> ComfortResult<ItemStack> {
        let stack = self
            .slots
            .get(slot)
            .and_then(Option::as_ref)
            .ok_or_else(|| ComfortError::not_found("slot is empty"))?;
        if count == 0 || count > stack.count || !self.contains(stack.item, count) {
            return Err(ComfortError::conflict("not enough items in slot"));
        }
        let out = ItemStack {
            count,
            ..stack.clone()
        };
        if let Some(stack) = &mut self.slots[slot] {
            stack.count -= count;
            if stack.count == 0 {
                self.slots[slot] = None;
            }
        }
        Ok(out)
    }

    /// Puts a stack into an empty slot or merges it completely.
    pub(super) fn put_slot(
        &mut self,
        catalog: &ItemCatalog,
        slot: usize,
        stack: ItemStack,
    ) -> ComfortResult<()> {
        let item = catalog.require(stack.item)?;
        let bound = stack.meta.as_ref().and_then(|m| m.bound_to);
        if bound.is_some() && bound != self.owner {
            return Err(ComfortError::forbidden("item is bound to another player"));
        }
        if slot >= self.slots.len() || !self.accepts(slot, item) {
            return Err(ComfortError::validation("item does not fit this slot"));
        }
        let max = u32::from(item.max_stack);
        match &mut self.slots[slot] {
            Some(s) if s.matches(&stack) && stack.count <= max.saturating_sub(s.count) => {
                s.count += stack.count
            }
            Some(_) => return Err(ComfortError::conflict("slot is occupied")),
            empty if stack.count <= max => *empty = Some(stack),
            _ => return Err(ComfortError::limit_exceeded("stack too large")),
        }
        Ok(())
    }

    /// Merges partial stacks and orders by category, item and metadata.
    pub(super) fn sort(&mut self, catalog: &ItemCatalog) -> ComfortResult<()> {
        if !self.filters.is_empty() {
            return Err(ComfortError::validation("container has fixed slots"));
        }
        let mut stacks: Vec<_> = self.slots.iter_mut().filter_map(Option::take).collect();
        stacks.sort_by(|a, b| {
            let key = |s: &ItemStack| (catalog.get(s.item).map(|i| i.category), s.item);
            key(a)
                .cmp(&key(b))
                .then_with(|| a.meta.cmp(&b.meta))
                .then(b.count.cmp(&a.count))
        });
        stacks.into_iter().try_for_each(|s| self.insert(catalog, s))
    }
}
