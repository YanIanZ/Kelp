//! Sewing. Cloth that goes into a machine is gone from the bag, and what is made or taken out is
//! new in it, each in one entry with the tile.
use super::super::sewing::{Act, Sewing};
use super::cases::{gone, At};
use super::*;

/// A changed machine, to be told once its batch is stored.
pub(in crate::listener) struct Sewn {
    pub cell: TileCell,
    pub ticket: u64,
    pub next: Sewing,
    pub gives: Vec<(u16, u32)>,
}

impl Ledger {
    pub async fn sew_later(
        &self,
        account: AccountId,
        id: &WorldId,
        ((x, y), raw): At,
        act: Act,
        level: u32,
    ) -> ComfortResult<Sewn> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        let tile = world.tile(p).filter(|t| u32::from(t.fg.0) == raw);
        let tile = tile.ok_or_else(gone)?;
        let words = world.detail(p).and_then(Words::read);
        let Some(Words::Sewing(sewing)) = words else {
            return Err(gone());
        };
        world.check_action(account, WorldAction::ModifyObjects, Some(p))?;
        let step = sewing.after(act, level)?;
        let all = state.economy.containers();
        let mut items = all.begin();
        let (what, count) = step.takes;
        if count > 0 {
            let what = item(what.into());
            if !all.get(bag)?.contains(what, count) {
                let text = match act {
                    Act::Spin(_) => "You need 4 of it for a bolt.",
                    _ => "You don't have that any more.",
                };
                return Err(ComfortError::conflict(text));
            }
            items.remove(all, bag, what, count)?;
        }
        for (raw, count) in &step.gives {
            let what = item((*raw).into());
            let stack = ItemStack::new(what, crate::base::num::convert(*count)?);
            let held = items.view(all, bag)?;
            let full = held.count(what) + u64::from(*count) > u64::from(CAPACITY);
            if full || !held.can_add(&self.catalog, &stack) {
                let text = "You don't have room in your backpack!";
                return Err(ComfortError::limit_exceeded(text));
            }
            items.add(all, &self.catalog, bag, stack)?;
        }
        let edit = match step.next == sewing {
            // Spinning leaves the machine as it is.
            true => None,
            false => {
                let mut tx = world.begin(1);
                let detail = Words::Sewing(step.next.clone()).detail();
                tx.set_detail(world, p, Some(detail))?;
                Some(world.stage(&tx, Authority::Server)?)
            }
        };
        let prepared = match &edit {
            Some(edit) => state.economy.prepare_terrain(items, edit.clone())?,
            // Without a tile in it, only a transaction may destroy and make items.
            None => {
                let cost = Bundle::default().item(item(what.into()), count);
                let gain = step.gives.iter().fold(Bundle::default(), |all, (raw, n)| {
                    all.item(item((*raw).into()), *n)
                });
                // Revisions of a bag never repeat, so neither do these keys.
                let held = all.get(bag)?.revision();
                let key = format!("spin:{}:{held}", bag.get());
                let tx = TransactionBuilder::new(&key, "spun")?
                    .charge(account, bag, &cost)
                    .reward(account, bag, &gain);
                state.economy.prepare(&self.catalog, tx, now_ms())?
            }
        };
        let ticket = self.absorb(state, prepared)?;
        if let Some(edit) = &edit {
            let live = state.worlds.get_mut(id).ok_or_else(gone)?;
            live.world.apply_edit(edit)?;
        }
        Ok(Sewn {
            cell: comfort_world::cell(tile),
            ticket,
            next: step.next,
            gives: step.gives,
        })
    }
}
