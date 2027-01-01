//! Cooking. What goes into an oven is gone at once, and a dish is made when it comes out.
use super::super::kitchen::{Act, Oven, Served};
use super::cases::{gone, At};
use super::*;

impl Ledger {
    pub async fn cook_later(
        &self,
        account: AccountId,
        id: &WorldId,
        ((x, y), raw): At,
        act: Act,
        now: u64,
    ) -> ComfortResult<(TileCell, u64, Served)> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        let tile = world.tile(p).filter(|t| u32::from(t.fg.0) == raw);
        let tile = tile.ok_or_else(gone)?;
        let words = world.detail(p).and_then(Words::read);
        let Some(Words::Oven(oven)) = words else {
            return Err(gone());
        };
        world.check_action(account, WorldAction::ModifyObjects, Some(p))?;
        let all = state.economy.containers();
        let mut items = all.begin();
        let (next, served) = match act {
            Act::Add(raw, heat) => {
                let what = item(raw.into());
                if !all.get(bag)?.contains(what, 1) {
                    return Err(ComfortError::conflict("You don't have that any more."));
                }
                items.remove(all, bag, what, 1)?;
                (oven.with(raw, heat, now)?, Served::Nothing)
            }
            Act::Serve => {
                if oven.food.is_empty() {
                    return Err(ComfortError::conflict("The oven is empty."));
                }
                let served = oven.served(raw, now);
                if let Served::Dish(dish, _) = served {
                    let what = item(dish.into());
                    let (held, one) = (all.get(bag)?, ItemStack::new(what, 1));
                    let full = held.count(what) >= u64::from(CAPACITY);
                    if full || !held.can_add(&self.catalog, &one) {
                        return Err(ComfortError::limit_exceeded(
                            "You don't have room in your backpack!",
                        ));
                    }
                    items.add(all, &self.catalog, bag, one)?;
                }
                (Oven::default(), served)
            }
        };
        let mut tx = world.begin(1);
        tx.set_detail(world, p, Some(Words::Oven(next).detail()))?;
        let edit = world.stage(&tx, Authority::Server)?;
        let prepared = state.economy.prepare_terrain(items, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok((comfort_world::cell(tile), ticket, served))
    }
}
