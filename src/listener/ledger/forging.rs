//! Forging. The heat of the forge, the material and the result change in one entry.
use super::super::forging::{self, Act, Forge};
use super::cases::{gone, At};
use super::*;

/// A forge that changed, to be told once its batch is stored.
pub(in crate::listener) struct Forged {
    pub place: (u32, u32),
    pub cell: TileCell,
    pub ticket: u64,
    pub forge: Forge,
}

impl Ledger {
    /// Heats the forge at a place, or works on the anvil there with the forge to its right.
    pub async fn forge_later(
        &self,
        account: AccountId,
        id: &WorldId,
        ((x, y), raw): At,
        act: Act,
        now: u64,
    ) -> ComfortResult<Forged> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        let tile = world.tile(p).filter(|t| u32::from(t.fg.0) == raw);
        tile.ok_or_else(gone)?;
        world.check_action(account, WorldAction::ModifyObjects, Some(p))?;
        let (place, at) = match act {
            Act::Fuel => ((x, y), p),
            Act::Make(_) => ((x + 1, y), p.offset(1, 0)),
        };
        let beside = || {
            let text = "The Anvil needs a Forge right next to it, on its right!";
            ComfortError::conflict(text)
        };
        let tile = world.tile(at).filter(|t| t.fg.0 == forging::FORGE);
        let tile = tile.ok_or_else(beside)?;
        let Some(Words::Forge(forge)) = world.detail(at).and_then(Words::read) else {
            return Err(beside());
        };
        // Another lock may protect it.
        world.check_action(account, WorldAction::ModifyObjects, Some(at))?;
        let (next, takes, gives) = match act {
            Act::Fuel => (forge.fueled(now)?, vec![(forging::FUEL, 1)], None),
            Act::Make(raw) => {
                let material = forging::material_of(raw).ok_or_else(gone)?;
                let takes = vec![(material, forging::PIECES), (forging::TOOLS, 1)];
                (forge.used(now)?, takes, Some(raw))
            }
        };
        let all = state.economy.containers();
        let mut items = all.begin();
        for (raw, count) in takes {
            let what = item(raw.into());
            if !all.get(bag)?.contains(what, count) {
                let name = super::super::blocks::name(raw.into());
                let name = name.unwrap_or("something".into());
                let text = format!("You need {count} {name} for that!");
                return Err(ComfortError::conflict(text));
            }
            items.remove(all, bag, what, count)?;
        }
        if let Some(raw) = gives {
            let (what, held) = (item(raw.into()), items.view(all, bag)?);
            let stack = ItemStack::new(what, 1);
            let full = held.count(what) >= u64::from(CAPACITY);
            if full || !held.can_add(&self.catalog, &stack) {
                let text = "You don't have room in your backpack!";
                return Err(ComfortError::limit_exceeded(text));
            }
            items.add(all, &self.catalog, bag, stack)?;
        }
        let mut tx = world.begin(1);
        tx.set_detail(world, at, Some(Words::Forge(next).detail()))?;
        let edit = world.stage(&tx, Authority::Server)?;
        let prepared = state.economy.prepare_terrain(items, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok(Forged {
            place,
            cell: comfort_world::cell(tile),
            ticket,
            forge: next,
        })
    }
}
