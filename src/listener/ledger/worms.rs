//! Caring for silkworms. What a worm gets and gives changes in one entry with its tile.
use super::super::worms::{Act, Step};
use super::cases::gone;
use super::*;

/// A worm that changed, to be told once its batch is stored.
pub(in crate::listener) struct Tended {
    pub cell: TileCell,
    pub ticket: u64,
    pub step: Step,
}

impl Ledger {
    pub async fn tend_later(
        &self,
        account: AccountId,
        id: &WorldId,
        (x, y): (u32, u32),
        (act, now): (&Act, u64),
        below: impl FnMut(u64) -> u64,
    ) -> ComfortResult<Tended> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        let tile = world.tile(p).ok_or_else(gone)?;
        let Some(Words::Worm(worm)) = world.detail(p).and_then(Words::read) else {
            return Err(gone());
        };
        world.check_action(account, WorldAction::ModifyObjects, Some(p))?;
        let step = worm.after(act, now, below)?;
        let all = state.economy.containers();
        let mut items = all.begin();
        // A toy that does not break has to be there too.
        if let Act::Use(raw) = act {
            if !all.get(bag)?.contains(item((*raw).into()), 1) {
                return Err(ComfortError::conflict("You don't have that any more."));
            }
        }
        if let Some(raw) = step.takes {
            items.remove(all, bag, item(raw.into()), 1)?;
        }
        if let Some((raw, count)) = step.gives {
            let what = item(raw.into());
            let stack = ItemStack::new(what, crate::base::num::convert(count)?);
            let held = all.get(bag)?;
            let full = held.count(what) + u64::from(count) > u64::from(CAPACITY);
            if full || !held.can_add(&self.catalog, &stack) {
                let text = "You don't have room in your backpack!";
                return Err(ComfortError::limit_exceeded(text));
            }
            items.add(all, &self.catalog, bag, stack)?;
        }
        let mut tx = world.begin(1);
        tx.set_detail(world, p, Some(Words::Worm(step.next.clone()).detail()))?;
        let edit = world.stage(&tx, Authority::Server)?;
        let prepared = state.economy.prepare_terrain(items, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok(Tended {
            cell: comfort_world::cell(tile),
            ticket,
            step,
        })
    }
}
