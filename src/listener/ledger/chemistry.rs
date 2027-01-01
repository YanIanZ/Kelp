//! Chemistry: what a laboratory mixes from the ground, and the tanks of a processor. Items, piles
//! and tiles of one step are in one entry.
use super::super::mixing;
use super::super::synth::{self, Act, Tank, TANKS};
use super::cases::{gone, At};
use super::*;
use crate::entities::{lying, Reward, Seen, GEMS};
use crate::worlds::TILE;

/// A machine that was closed.
pub(in crate::listener) struct Mixed {
    pub cell: TileCell,
    pub ticket: u64,
    pub seen: Vec<Seen>,
    /// What it made, or why it made nothing.
    pub made: Result<(u16, u32), String>,
}

/// Tanks that changed, to be told once the batch is stored.
#[derive(Debug)]
pub(in crate::listener) struct Synthed {
    pub ticket: u64,
    pub tiles: Vec<((u32, u32), TileCell, Tank)>,
    pub left: usize,
    pub solved: bool,
}

/// A processor, and its tanks if all of them are there.
type Found = (TilePos, Option<[Tank; TANKS]>);

fn row(world: &World, p: TilePos) -> Option<Found> {
    let raw = |p| world.tile(p).map_or(0, |t| t.fg.0);
    // From a tank it is the next one to the left, with nothing but tanks in between.
    let mut to_left = (0..=TANKS as i32).map(|n| p.offset(-n, 0));
    let start = to_left.find(|q| raw(*q) != synth::TANK)?;
    if raw(start) != synth::PROCESSOR {
        return None;
    }
    let mut tanks = [Tank::default(); TANKS];
    for (n, tank) in (1..).zip(&mut tanks) {
        let q = start.offset(n, 0);
        let words = world.detail(q).and_then(Words::read);
        match words.filter(|_| raw(q) == synth::TANK) {
            Some(Words::Tank(there)) => *tank = there,
            _ => return Some((start, None)),
        }
    }
    Some((start, Some(tanks)))
}
fn spot(p: TilePos) -> ComfortResult<(u32, u32)> {
    let number = |n: i32| crate::base::num::convert(n);
    Ok((number(p.x)?, number(p.y)?))
}

impl Ledger {
    /// Closes a machine and mixes what lies in it.
    pub async fn mix_later(
        &self,
        account: AccountId,
        id: &WorldId,
        ((x, y), raw): At,
    ) -> ComfortResult<Mixed> {
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let ground = self.ground_of(state, id)?;
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        let mut tile = world
            .tile(p)
            .filter(|t| u32::from(t.fg.0) == raw)
            .ok_or_else(gone)?;
        world.check_action(account, WorldAction::ModifyObjects, Some(p))?;
        let kind = super::super::blocks::find(raw).ok_or_else(gone)?.kind;
        tile.flags = super::super::decor::keeps(tile.flags, kind.flags(false));
        let mut tx = world.begin(1);
        tx.set(world, p, tile)?;
        tx.set_detail(world, p, Some(Words::Switch(false).detail()))?;
        let mut edit = world.stage(&tx, Authority::Server)?;

        let mut inside = BTreeMap::new();
        for pile in lying(world, &state.economy)? {
            if pile.spot() == (x, y) && pile.item != GEMS {
                let raw: u16 = crate::base::num::convert(pile.item.get())?;
                *inside.entry(raw).or_insert(0) += pile.count;
            }
        }
        let inside: Vec<_> = inside.into_iter().collect();
        let mut items = state.economy.containers().begin();
        let mut seen = Vec::new();
        let made = match mixing::mix(&inside) {
            Err(why) => Err(why.message().to_owned()),
            Ok(brew) => {
                let all = (world, &state.economy, &self.catalog);
                let takes = brew.takes.iter().map(|t| (item(t.0.into()), t.1));
                let gives = Reward {
                    item: item(brew.gives.0.into()),
                    count: brew.gives.1,
                    x: x * TILE + TILE / 4,
                    y: y * TILE + TILE / 4,
                };
                let (places, changed) = super::ground::RULES.brew(
                    all,
                    &mut items,
                    ground,
                    ((x, y), &takes.collect::<Vec<_>>()),
                    &gives,
                    now_ms(),
                )?;
                if let Some(places) = places {
                    world.join_ground(&mut edit, places)?;
                }
                seen = changed;
                Ok(brew.gives)
            }
        };
        let prepared = state.economy.prepare_terrain(items, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok(Mixed {
            cell: comfort_world::cell(tile),
            ticket,
            seen,
            made,
        })
    }

    /// The processor of a tile, and its tanks if there are enough of them.
    pub async fn synth(
        &self,
        id: &WorldId,
        (x, y): (u32, u32),
    ) -> Option<((u32, u32), Option<[Tank; TANKS]>)> {
        let state = self.state.lock().await;
        let p = TilePos::new(i32::try_from(x).ok()?, i32::try_from(y).ok()?);
        let (start, tanks) = row(&state.worlds.get(id)?.world, p)?;
        Some((spot(start).ok()?, tanks))
    }

    /// Starts or stops a synthesis, or uses a tool on a tank. `below` gives random numbers.
    pub async fn synth_later(
        &self,
        account: AccountId,
        id: &WorldId,
        ((x, y), raw): At,
        act: Act,
        mut below: impl FnMut(u64) -> u64,
    ) -> ComfortResult<Synthed> {
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        let mut guard = self.state.lock().await;
        let state = &mut *guard;
        Self::room(state)?;
        let bag = self.open_bag(state, account)?;
        let world = &state.worlds.get(id).ok_or_else(gone)?.world;
        let p = TilePos::new(crate::base::num::convert(x)?, crate::base::num::convert(y)?);
        let tile = world.tile(p).filter(|t| u32::from(t.fg.0) == raw);
        tile.ok_or_else(gone)?;
        let Some((start, tanks)) = row(world, p) else {
            return refuse("This tank isn't connected to a Chemsynth Processor!");
        };
        let Some(old) = tanks else {
            return refuse("Place 10 Chemsynth Tanks to the right of the Processor!");
        };
        // A lock may protect only some of them.
        for n in 0..=TANKS as i32 {
            let q = Some(start.offset(n, 0));
            world.check_action(account, WorldAction::ModifyObjects, q)?;
        }
        let all = state.economy.containers();
        let held = all.get(bag)?;
        let mut items = all.begin();
        let runs = synth::runs(&old);
        let mut solved = false;
        let new = match act {
            Act::Start if runs => return refuse("A synthesis goes on already."),
            Act::Start => {
                let enough = |raw: &u16| held.contains(item((*raw).into()), synth::NEEDED);
                if !synth::CHEMICALS.iter().all(enough) {
                    return refuse("You need at least 5 of each Chemical to start!");
                }
                synth::puzzle(&mut below)
            }
            Act::Stop => [Tank::default(); TANKS],
            Act::Use(tool) => {
                let at = usize::try_from(p.x - start.x - 1).map_err(|_| gone())?;
                let next = synth::after(&old, (tool, at), below(u64::from(u32::MAX)));
                let Some(next) = next.filter(|_| runs) else {
                    return refuse("Wrench the Chemsynth Processor to start a synthesis!");
                };
                if next == old {
                    return refuse("That tool does nothing on this tank.");
                }
                let has = |raw: u16| held.contains(item(raw.into()), 1);
                if !has(tool) {
                    return refuse("You don't have that any more.");
                }
                if !has(old[at].now) {
                    let name = super::super::blocks::name(old[at].now.into());
                    let name = name.unwrap_or("chemical".into());
                    let text = format!("You need a {name} to use a tool on this tank!");
                    return refuse(&text);
                }
                items.remove(all, bag, item(old[at].now.into()), 1)?;
                solved = synth::left(&next) == 0;
                if solved {
                    let what = item(synth::SYNTHETIC.into());
                    let stack = ItemStack::new(what, 1);
                    let full = held.count(what) >= u64::from(CAPACITY);
                    if full || !items.view(all, bag)?.can_add(&self.catalog, &stack) {
                        let text = "You don't have room in your backpack!";
                        return Err(ComfortError::limit_exceeded(text));
                    }
                    items.add(all, &self.catalog, bag, stack)?;
                    [Tank::default(); TANKS]
                } else {
                    next
                }
            }
        };
        let mut tx = world.begin(TANKS);
        let mut tiles = Vec::new();
        for (n, (was, is)) in (1..).zip(old.iter().zip(new)) {
            if *was == is {
                continue;
            }
            let q = start.offset(n, 0);
            tx.set_detail(world, q, Some(Words::Tank(is).detail()))?;
            let tile = world.tile(q).ok_or_else(gone)?;
            tiles.push((spot(q)?, comfort_world::cell(tile), is));
        }
        if tiles.is_empty() {
            return refuse("Nothing goes on here.");
        }
        let edit = world.stage(&tx, Authority::Server)?;
        let prepared = state.economy.prepare_terrain(items, edit.clone())?;
        let ticket = self.absorb(state, prepared)?;
        let live = state.worlds.get_mut(id).ok_or_else(gone)?;
        live.world.apply_edit(&edit)?;
        Ok(Synthed {
            ticket,
            tiles,
            left: synth::left(&new),
            solved,
        })
    }
}
