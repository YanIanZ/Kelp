//! World Locks in containers. They are changed for others of the same worth, never for more.
use super::super::wealth::{Locks, DIAMOND, HUNDRED, WORLD};
use super::*;
use crate::base::ContainerId;
use crate::inventory::{Containers, InventoryTransaction};

pub(super) fn locks(container: &Container) -> Locks {
    let count = |raw: u32| container.count(item(raw.into())) as u32;
    Locks {
        world: count(WORLD),
        diamond: count(DIAMOND),
    }
}

impl Ledger {
    /// Makes the locks of a container exactly these. Those that go leave their place first.
    pub(super) fn set_locks(
        &self,
        all: &Containers,
        items: &mut InventoryTransaction,
        id: ContainerId,
        want: Locks,
    ) -> ComfortResult<()> {
        let have = locks(items.view(all, id)?);
        let kinds = [
            (WORLD, have.world, want.world),
            (DIAMOND, have.diamond, want.diamond),
        ];
        for (raw, have, want) in kinds {
            if have > want {
                items.remove(all, id, item(raw.into()), have - want)?;
            }
        }
        for (raw, have, want) in kinds {
            if want > have {
                let stack = ItemStack::new(item(raw.into()), want - have);
                if !items.view(all, id)?.can_add(&self.catalog, &stack) {
                    let text = "You don't have room in your backpack!";
                    return Err(ComfortError::limit_exceeded(text));
                }
                items.add(all, &self.catalog, id, stack)?;
            }
        }
        Ok(())
    }

    /// A hundred World Locks for a Diamond Lock, or back.
    pub async fn change_lock_later(&self, account: AccountId, raw: u32) -> ComfortResult<u64> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let held = state.economy.containers().get(bag)?;
        let (have, revision) = (locks(held), held.revision());
        let next = have.changed(raw).map_err(ComfortError::conflict)?;
        let (gone, made) = match next.diamond > have.diamond {
            true => ((WORLD, HUNDRED), (DIAMOND, 1)),
            false => ((DIAMOND, 1), (WORLD, HUNDRED)),
        };
        let some = |(raw, n): (u32, u32)| Bundle::default().item(item(raw.into()), n);
        // Revisions of a bag never repeat, so neither do these keys.
        let key = format!("locks:{}:{revision}", bag.get());
        let tx = TransactionBuilder::new(&key, "locks changed")?
            .charge(account, bag, &some(gone))
            .reward(account, bag, &some(made));
        let prepared = state.economy.prepare(&self.catalog, tx, now_ms())?;
        self.absorb(state, prepared)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Tests have no item file, which makes them.
    pub fn locks() -> impl Iterator<Item = ComfortResult<ItemDefinition>> {
        [
            (WORLD, "world_lock", "World Lock"),
            (DIAMOND, "diamond_lock", "Diamond Lock"),
        ]
        .into_iter()
        .map(|(id, key, name)| {
            let new = ItemBuilder::new(id.into(), key, name);
            new.stack(CAPACITY as u16).build()
        })
    }
}
