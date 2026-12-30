//! Rules for items lying in a world: where they may be dropped, which ones join, and who
//! reaches them. Nothing here changes anything. The caller stores the result as one entry.
use crate::base::{ComfortError, ComfortResult, ContainerId, ItemId, TilePos, Vec2};
use crate::economy::Economy;
use crate::inventory::{Container, InventoryTransaction, ItemStack};
use crate::items::ItemCatalog;
use crate::worlds::{GroundEdit, Pile, TileGrid, World, WorldEdit, TILE};
use std::collections::{BTreeMap, BTreeSet};

/// Gems are items only while they lie somewhere. Whoever takes them gets money.
pub const GEMS: ItemId = match ItemId::new(112) {
    Some(id) => id,
    None => unreachable!(),
};

/// The fewest piles for a number of gems, in the amounts that clients have a picture for.
pub fn coins(mut gems: u32) -> Vec<u32> {
    let mut out = Vec::new();
    for coin in [100, 50, 10, 5, 1] {
        out.extend(std::iter::repeat_n(coin, (gems / coin) as usize));
        gems %= coin;
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroundRules {
    /// Most of an item in one pile, if the item itself allows that many.
    pub stack: u32,
    /// Most piles in a world. Every change stores the whole container.
    pub piles: usize,
    /// Most piles that may already lie where another one is dropped.
    pub crowd: usize,
    /// Distance in pixels, along each axis, at which equal items join.
    pub near: u32,
    /// Tiles between a player and a pile, along each axis.
    pub reach: u32,
}
impl Default for GroundRules {
    fn default() -> Self {
        Self {
            stack: 200,
            piles: 512,
            crowd: 20,
            near: 16,
            reach: 5,
        }
    }
}

/// A pile as players see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lying {
    pub pile: u64,
    pub item: ItemId,
    pub count: u32,
    pub x: u32,
    pub y: u32,
}
impl Lying {
    /// The tile it lies on. A pile is half a tile wide, and what counts is its middle.
    pub fn spot(&self) -> (u32, u32) {
        ((self.x + TILE / 4) / TILE, (self.y + TILE / 4) / TILE)
    }
}
/// What becomes visible once a move is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    New(Lying),
    /// Another number of items in a pile that was there before.
    Count(Lying),
    Gone(u64),
    /// Its gems are in a bigger pile now. Nobody took it.
    Merged(u64),
}

/// Commit `items` and `edit` together, see [`Economy::prepare_terrain`].
#[derive(Debug)]
pub struct GroundMove {
    pub items: InventoryTransaction,
    /// `None` if no pile appeared or went away.
    pub edit: Option<WorldEdit>,
    pub seen: Vec<Seen>,
    /// How many items were moved.
    pub count: u32,
    /// How many gems were taken off the ground. The caller has to pay them out in the same
    /// entry, see [`Economy::prepare_find`].
    pub gems: u32,
}

/// Items that nobody had before, and where they appear in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reward {
    pub item: ItemId,
    pub count: u32,
    pub x: u32,
    pub y: u32,
}

/// The ground while several things are laid on it.
struct Layout<'a> {
    rules: &'a GroundRules,
    economy: &'a Economy,
    catalog: &'a ItemCatalog,
    container: ContainerId,
    slot_of: BTreeMap<u64, usize>,
    /// By slot, whether something is in it.
    taken: Vec<bool>,
    lying: Vec<Lying>,
    next: u64,
    new: Vec<(u64, Option<Pile>)>,
    seen: Vec<Seen>,
}
impl<'a> Layout<'a> {
    fn of(
        rules: &'a GroundRules,
        (world, economy, catalog): (&World, &'a Economy, &'a ItemCatalog),
        container: ContainerId,
    ) -> ComfortResult<Self> {
        let slots = economy.containers().get(container)?.slots();
        let piles = world.ground().into_iter().flat_map(|g| g.piles());
        Ok(Self {
            rules,
            economy,
            catalog,
            container,
            slot_of: piles.map(|(n, p)| (*n, p.slot as usize)).collect(),
            taken: slots.iter().map(Option::is_some).collect(),
            lying: lying(world, economy)?,
            next: world.ground().map_or(1, |g| g.next()),
            new: Vec::new(),
            seen: Vec::new(),
        })
    }
    fn near(&self, l: &Lying, (x, y): (u32, u32)) -> bool {
        l.x.abs_diff(x) <= self.rules.near && l.y.abs_diff(y) <= self.rules.near
    }

    /// Fills up piles of the same item close by, then starts new ones. `put` moves or makes the
    /// items for one slot.
    fn lay(
        &mut self,
        items: &mut InventoryTransaction,
        (item, count): (ItemId, u32),
        (x, y): (u32, u32),
        now: u64,
        put: impl Fn(&mut InventoryTransaction, usize, u32) -> ComfortResult<()>,
    ) -> ComfortResult<()> {
        let most = u32::from(self.catalog.require(item)?.max_stack).min(self.rules.stack);
        let mut left = count;
        for i in 0..self.lying.len() {
            let old = self.lying[i];
            if left == 0 || old.item != item || old.count >= most || !self.near(&old, (x, y)) {
                continue;
            }
            let n = left.min(most - old.count);
            put(items, self.slot_of[&old.pile], n)?;
            left -= n;
            self.lying[i].count += n;
            self.seen.push(Seen::Count(self.lying[i]));
        }
        while left > 0 {
            let n = left.min(most);
            self.start(items, (item, n), (x, y), now, &put)?;
            left -= n;
        }
        Ok(())
    }
    /// Begins a new pile.
    fn start(
        &mut self,
        items: &mut InventoryTransaction,
        (item, count): (ItemId, u32),
        (x, y): (u32, u32),
        now: u64,
        put: impl Fn(&mut InventoryTransaction, usize, u32) -> ComfortResult<()>,
    ) -> ComfortResult<()> {
        let slot = self.free_slot(items)?;
        put(items, slot, count)?;
        let (pile, slot_number) = (self.next, slot as u32);
        self.next += 1;
        self.taken[slot] = true;
        self.slot_of.insert(pile, slot);
        let place = Pile {
            slot: slot_number,
            x,
            y,
            at: now,
        };
        self.new.push((pile, Some(place)));
        let lying = Lying {
            pile,
            item,
            count,
            x,
            y,
        };
        self.lying.push(lying);
        self.seen.push(Seen::New(lying));
        Ok(())
    }
    /// Lays gems down and changes them, with those close by, into the fewest piles.
    fn lay_gems(
        &mut self,
        items: &mut InventoryTransaction,
        gems: u32,
        spot: (u32, u32),
        now: u64,
    ) -> ComfortResult<()> {
        let near = self.lying.iter().filter(|l| l.item == GEMS);
        let near: Vec<_> = near.filter(|l| self.near(l, spot)).copied().collect();
        let mut wanted = coins(near.iter().map(|l| l.count).sum::<u32>() + gems);
        let all = self.economy.containers();
        for old in near {
            if let Some(same) = wanted.iter().position(|n| *n == old.count) {
                wanted.swap_remove(same);
                continue;
            }
            let slot = self.slot_of.remove(&old.pile);
            let slot = slot.ok_or_else(|| ComfortError::internal("a pile without a slot"))?;
            items.clear_slot(all, self.container, slot)?;
            self.taken[slot] = false;
            self.lying.retain(|l| l.pile != old.pile);
            self.new.push((old.pile, None));
            self.seen.push(Seen::Merged(old.pile));
        }
        let (catalog, ground) = (self.catalog, self.container);
        for n in wanted {
            self.start(items, (GEMS, n), spot, now, |items, slot, n| {
                items.add_to_slot(all, catalog, (ground, slot), ItemStack::new(GEMS, n))
            })?;
        }
        Ok(())
    }
    /// Destroys items that lie on a tile.
    fn take(
        &mut self,
        items: &mut InventoryTransaction,
        item: ItemId,
        count: u32,
        (x, y): (u32, u32),
    ) -> ComfortResult<()> {
        let all = self.economy.containers();
        let mut left = count;
        let inside = |l: &Lying| l.item == item && l.spot() == (x, y);
        let piles: Vec<_> = self.lying.iter().filter(|l| inside(l)).copied().collect();
        for old in piles {
            let n = left.min(old.count);
            if n == 0 {
                break;
            }
            left -= n;
            let slot = self.slot_of[&old.pile];
            items.clear_slot(all, self.container, slot)?;
            if n < old.count {
                let rest = Lying {
                    count: old.count - n,
                    ..old
                };
                let stack = ItemStack::new(item, rest.count);
                items.add_to_slot(all, self.catalog, (self.container, slot), stack)?;
                let mut known = self.lying.iter_mut();
                if let Some(l) = known.find(|l| l.pile == old.pile) {
                    *l = rest;
                }
                self.seen.push(Seen::Count(rest));
                continue;
            }
            self.slot_of.remove(&old.pile);
            self.taken[slot] = false;
            self.lying.retain(|l| l.pile != old.pile);
            self.new.push((old.pile, None));
            self.seen.push(Seen::Merged(old.pile));
        }
        match left {
            0 => Ok(()),
            _ => Err(ComfortError::conflict("Something is missing.")),
        }
    }
    fn free_slot(&mut self, items: &mut InventoryTransaction) -> ComfortResult<usize> {
        if let Some(slot) = self.taken.iter().position(|t| !t) {
            return Ok(slot);
        }
        let slots = self.taken.len();
        if slots >= self.rules.piles {
            let text = "Too much lies around in this world.";
            return Err(ComfortError::limit_exceeded(text));
        }
        let more = (slots * 2).min(self.rules.piles);
        items.grow(self.economy.containers(), self.container, more)?;
        self.taken.resize(more, false);
        Ok(slots)
    }
    fn finish(self) -> (Option<GroundEdit>, Vec<Seen>) {
        let edit = GroundEdit {
            container: self.container,
            piles: self.new,
        };
        ((!edit.piles.is_empty()).then_some(edit), self.seen)
    }
}

/// Everything that lies in a world.
pub fn lying(world: &World, economy: &Economy) -> ComfortResult<Vec<Lying>> {
    let Some(ground) = world.ground() else {
        return Ok(Vec::new());
    };
    let container = economy.containers().get(ground.container())?;
    let piles = ground.piles().iter();
    piles.map(|(n, pile)| view(container, *n, pile)).collect()
}
fn view(container: &Container, n: u64, pile: &Pile) -> ComfortResult<Lying> {
    let stack = container.slots().get(pile.slot as usize);
    let stack = stack
        .and_then(Option::as_ref)
        .ok_or_else(|| ComfortError::storage("a pile without items"))?;
    Ok(Lying {
        pile: n,
        item: stack.item,
        count: stack.count,
        x: pile.x,
        y: pile.y,
    })
}

/// Whether piles and items belong together one to one. Both are stored as one entry, so
/// anything else is damage.
pub fn check(world: &World, economy: &Economy) -> ComfortResult<()> {
    let Some(ground) = world.ground() else {
        return Ok(());
    };
    let stacks = economy.containers().get(ground.container())?.stacks();
    match lying(world, economy)?.len() == stacks.count() {
        true => Ok(()),
        false => Err(ComfortError::storage("items on the ground without a place")),
    }
}

impl GroundRules {
    /// Drops items from a bag. `ground` is the container of the world.
    pub fn drop_items(
        &self,
        (world, economy, catalog): (&World, &Economy, &ItemCatalog),
        (bag, ground): (ContainerId, ContainerId),
        (item, count): (ItemId, u32),
        (x, y): (u32, u32),
        now: u64,
    ) -> ComfortResult<GroundMove> {
        let kind = catalog.require(item)?;
        if !kind.tradable {
            return Err(ComfortError::forbidden("You can't drop that."));
        }
        let most = self.stack.min(kind.max_stack.into());
        if count == 0 || count > most {
            return Err(ComfortError::validation("You can't drop that many."));
        }
        // A pile is half a tile wide. What counts is where its middle is.
        let middle = tile(x + TILE / 4, y + TILE / 4);
        if world.tile(middle).is_none_or(|t| t.is_solid()) {
            return Err(ComfortError::conflict(
                "You can't drop that here, face somewhere with open space.",
            ));
        }
        let mut layout = Layout::of(self, (world, economy, catalog), ground)?;
        let joins = |l: &Lying| layout.near(l, (x, y)) && l.item == item && l.count + count <= most;
        let around = layout.lying.iter().filter(|l| layout.near(l, (x, y)));
        if around.count() > self.crowd && !layout.lying.iter().any(joins) {
            return Err(ComfortError::limit_exceeded(
                "You can't drop that here, find an emptier spot!",
            ));
        }
        let mut items = economy.containers().begin();
        layout.lay(&mut items, (item, count), (x, y), now, |items, slot, n| {
            pour(items, economy, catalog, (bag, ground, slot), item, n)
        })?;
        let (edit, seen) = layout.finish();
        Ok(GroundMove {
            items,
            edit: edit.map(|e| world.stage_ground(e)).transpose()?,
            seen,
            count,
            gems: 0,
        })
    }

    /// Lays new items down, such as what a broken block leaves. The caller stores the edit of
    /// the ground with the one of the tile, see [`World::join_ground`].
    pub fn lay_out(
        &self,
        (world, economy, catalog): (&World, &Economy, &ItemCatalog),
        items: &mut InventoryTransaction,
        ground: ContainerId,
        goods: &[Reward],
        now: u64,
    ) -> ComfortResult<(Option<GroundEdit>, Vec<Seen>)> {
        let mut layout = Layout::of(self, (world, economy, catalog), ground)?;
        for goods in goods.iter().filter(|g| g.count > 0) {
            let (item, spot) = (goods.item, (goods.x, goods.y));
            if item == GEMS {
                layout.lay_gems(items, goods.count, spot, now)?;
                continue;
            }
            layout.lay(items, (item, goods.count), spot, now, |items, slot, n| {
                let stack = ItemStack::new(item, n);
                items.add_to_slot(economy.containers(), catalog, (ground, slot), stack)
            })?;
        }
        Ok(layout.finish())
    }

    /// Uses up piles on a tile and lays down what became of them. The caller stores it like
    /// [`Self::lay_out`].
    pub fn brew(
        &self,
        (world, economy, catalog): (&World, &Economy, &ItemCatalog),
        items: &mut InventoryTransaction,
        ground: ContainerId,
        ((x, y), takes): ((u32, u32), &[(ItemId, u32)]),
        gives: &Reward,
        now: u64,
    ) -> ComfortResult<(Option<GroundEdit>, Vec<Seen>)> {
        let mut layout = Layout::of(self, (world, economy, catalog), ground)?;
        for (item, count) in takes {
            layout.take(items, *item, *count, (x, y))?;
        }
        let (all, spot) = (economy.containers(), (gives.x, gives.y));
        let what = (gives.item, gives.count);
        layout.lay(items, what, spot, now, |items, slot, n| {
            let stack = ItemStack::new(gives.item, n);
            items.add_to_slot(all, catalog, (ground, slot), stack)
        })?;
        Ok(layout.finish())
    }

    /// Takes as much of a pile as fits. `from` is the middle of the player as the server
    /// knows it, `hold` the most a bag may have of one item, and `purse` how many more gems
    /// the player may have. Gems are only taken as a whole pile.
    pub fn pick_up(
        &self,
        (world, economy, catalog): (&World, &Economy, &ItemCatalog),
        bag: ContainerId,
        pile: u64,
        from: Vec2,
        hold: u32,
        purse: u64,
    ) -> ComfortResult<GroundMove> {
        let gone = || ComfortError::not_found("nothing here");
        let ground = world.ground().ok_or_else(gone)?;
        let place = ground.piles().get(&pile).ok_or_else(gone)?;
        let there = tile(place.x + TILE / 4, place.y + TILE / 4);
        if !from.is_finite() || !self.reaches(world.grid(), from.tile(), there) {
            return Err(ComfortError::forbidden("out of reach"));
        }
        let all = economy.containers();
        let old = view(all.get(ground.container())?, pile, place)?;
        let slot = place.slot as usize;
        let taken = GroundEdit {
            container: ground.container(),
            piles: vec![(pile, None)],
        };
        if old.item == GEMS {
            if u64::from(old.count) > purse {
                return Err(ComfortError::limit_exceeded("You can't carry more gems."));
            }
            let mut items = all.begin();
            items.clear_slot(all, ground.container(), slot)?;
            return Ok(GroundMove {
                items,
                edit: Some(world.stage_ground(taken)?),
                seen: vec![Seen::Gone(pile)],
                count: old.count,
                gems: old.count,
            });
        }
        let target = all.get(bag)?;
        let held = u32::try_from(target.count(old.item)).unwrap_or(u32::MAX);
        let stack = all.get(ground.container())?.slots()[slot].clone();
        let stack = stack.ok_or_else(gone)?;
        let fits = |n: u32| {
            let mut part = stack.clone();
            part.count = n;
            target.can_add(catalog, &part)
        };
        // Largest number that fits. What fits less also fits, so halving works.
        let (mut low, mut high) = (0, old.count.min(hold.saturating_sub(held)));
        while low < high {
            let middle = high - (high - low) / 2;
            match fits(middle) {
                true => low = middle,
                false => high = middle - 1,
            }
        }
        if low == 0 {
            return Err(ComfortError::limit_exceeded("Your backpack is full."));
        }
        let mut items = all.begin();
        items.move_item(all, catalog, (ground.container(), slot), bag, None, low)?;
        let rest = old.count - low;
        let (edit, seen) = match rest {
            0 => (Some(world.stage_ground(taken)?), Seen::Gone(pile)),
            count => (None, Seen::Count(Lying { count, ..old })),
        };
        Ok(GroundMove {
            items,
            edit,
            seen: vec![seen],
            count: low,
            gems: 0,
        })
    }

    /// Whether there is a way without walls that stays close to both ends. The last tile may
    /// be solid, because somebody can build where an item lies.
    fn reaches(&self, grid: &TileGrid, from: TilePos, to: TilePos) -> bool {
        if from.chebyshev(to) > self.reach {
            return false;
        }
        let mut seen = BTreeSet::from([from]);
        let mut queue = vec![from];
        let mut next = 0;
        while next < queue.len() {
            let p = queue[next];
            next += 1;
            if p == to {
                return true;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let q = p.offset(dx, dy);
                let open = q == to || grid.get(q).is_some_and(|t| !t.is_solid());
                if open && from.chebyshev(q) <= self.reach && seen.insert(q) {
                    queue.push(q);
                }
            }
        }
        false
    }
}

fn tile(x: u32, y: u32) -> TilePos {
    TilePos::new((x / TILE) as i32, (y / TILE) as i32)
}

/// Moves items from any stacks of a bag to one slot.
fn pour(
    items: &mut InventoryTransaction,
    economy: &Economy,
    catalog: &ItemCatalog,
    (bag, ground, slot): (ContainerId, ContainerId, usize),
    item: ItemId,
    count: u32,
) -> ComfortResult<()> {
    let all = economy.containers();
    let mut left = count;
    while left > 0 {
        let stacks = items.view(all, bag)?.slots().iter().enumerate();
        let found = stacks
            .filter_map(|(i, s)| Some((i, s.as_ref()?)))
            .find(|(_, s)| s.item == item)
            .map(|(i, s)| (i, s.count.min(left)));
        let (from, n) = found.ok_or_else(|| ComfortError::conflict("You don't have that many."))?;
        items.move_item(all, catalog, (bag, from), ground, Some(slot), n)?;
        left -= n;
    }
    Ok(())
}
