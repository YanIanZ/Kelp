//! Finding and buying items, and wearing clothes. What a player wears stays in the bag, so
//! putting it on moves nothing of value.
use super::menus::{Place, Sheet, Step};
use super::records::Follow;
use super::*;
use crate::dialogs::Tone;
use crate::inventory::Outfit;
use crate::text::{RichText, TextColor};

const ROWS: usize = 6;

const SOIL: [(u16, &str, u16); 2] = [(2, "Dirt", 10), (10, "Rock", 30)];

/// How many of an item the store sells at once, and for how many gems.
pub(super) fn store_price(raw: u32) -> Option<(u8, u16)> {
    if let Some(soil) = SOIL.iter().find(|s| u32::from(s.0) == raw) {
        return Some((blocks::PACK, soil.2));
    }
    let mut shelf = kitchen::PANTRY
        .iter()
        .chain(&sewing::BOLTS)
        .chain(&forging::SUPPLIES)
        .chain(&worms::SUPPLIES)
        .chain(&effects::SHELF)
        .chain(&decor::SHELF)
        .chain(&colors::SHELF)
        .chain(&fishing::SHELF);
    if let Some(food) = shelf.find(|p| u32::from(p.0) == raw) {
        return Some((kitchen::PORTION, food.1));
    }
    let mut single = [effects::ELIXIR, pets::WHISTLE]
        .into_iter()
        .chain(decor::STRONG);
    if let Some(one) = single.find(|s| u32::from(s.0) == raw) {
        return Some((1, one.1));
    }
    if let Some(tool) = synth::TOOLS.iter().find(|t| u32::from(t.0) == raw) {
        return Some((1, tool.1));
    }
    let block = blocks::find(raw).map(|b| (b.pack(), b.price));
    let sold = block.or_else(|| blocks::cloth(raw).map(|c| (1, c.price)));
    // Without a price it is only made or found.
    sold.filter(|s| s.1 > 0)
}

/// One line of the list of items.
struct Good {
    id: u16,
    name: &'static str,
    what: &'static str,
    count: u8,
    price: u32,
}

/// The same as [`goods`]. What the original store has costs what it costs there.
fn offered(find: &str, original: bool) -> Vec<Good> {
    let mut all = goods(find);
    for good in all.iter_mut().filter(|_| original) {
        if let Some(price) = wares::price(good.id) {
            (good.count, good.price) = (1, price);
        }
    }
    all
}
/// Everything for sale whose name has all the words, in the order of the item file.
fn goods(find: &str) -> Vec<Good> {
    let words: Vec<_> = find.split_whitespace().map(str::to_lowercase).collect();
    let soil = SOIL.map(|(id, name, price)| Good {
        id,
        name,
        what: "Block",
        count: blocks::PACK,
        price: price.into(),
    });
    let blocks = blocks::all().iter().map(|b| Good {
        id: b.id,
        name: b.name,
        what: match b.kind {
            blocks::Kind::Solid => "Block",
            blocks::Kind::Decor => "Decoration",
            blocks::Kind::Platform => "Platform",
            blocks::Kind::Wall => "Background",
            blocks::Kind::Sign => "Sign",
            blocks::Kind::Door => "Door",
            blocks::Kind::Marker => "Marker",
            blocks::Kind::Board => "Board",
            blocks::Kind::Mailbox | blocks::Kind::SolidMailbox => "Mailbox",
            blocks::Kind::Dice => "Dice",
            blocks::Kind::Case(cases::Form::Gifts) => "Donation",
            blocks::Kind::Case(cases::Form::Mannequin) => "Mannequin",
            blocks::Kind::Case(_) => "Display",
            blocks::Kind::Vending => "Machine",
            blocks::Kind::Locker => "Storage",
            blocks::Kind::Provides => "Provider",
            blocks::Kind::Oven => "Oven",
            blocks::Kind::Sewing | blocks::Kind::Mixer => "Machine",
            blocks::Kind::Forge | blocks::Kind::Anvil => "Forging",
            blocks::Kind::Synth | blocks::Kind::Tank => "Chemsynth",
            blocks::Kind::Worm => "Silkworm",
            blocks::Kind::Cage | blocks::Kind::Trainer => "Battle Pet",
            blocks::Kind::Hurts => "Hazard",
            blocks::Kind::Steam(_) => "Steam",
            blocks::Kind::Checkpoint => "Checkpoint",
            blocks::Kind::Switch | blocks::Kind::SolidSwitch => "Switch",
            blocks::Kind::Gate => "Gate",
            blocks::Kind::Lock => "Lock",
            blocks::Kind::Weather(_) | blocks::Kind::Sky(_) => "Weather",
        },
        count: b.pack(),
        price: b.price.into(),
    });
    let clothes = blocks::clothes().iter().map(|c| Good {
        id: c.id,
        name: c.name,
        what: blocks::SLOTS[usize::from(c.slot)],
        count: 1,
        price: c.price.into(),
    });
    let several = |p: &(u16, u16), what| (p.0, p.1, kitchen::PORTION, what);
    let food = kitchen::PANTRY.iter().map(|p| several(p, "Ingredient"));
    let cloth = sewing::BOLTS.iter().map(|b| several(b, "Cloth"));
    let tools = synth::TOOLS.iter().map(|t| (t.0, t.1, 1, "Chemsynth"));
    let supplies = forging::SUPPLIES.iter().map(|s| several(s, "Forging"));
    let care = worms::SUPPLIES.iter().map(|s| several(s, "Silkworm"));
    let fun = effects::SHELF.iter().map(|s| several(s, "Potion"));
    let fun = fun.chain([(effects::ELIXIR.0, effects::ELIXIR.1, 1, "Potion")]);
    let shelf = food.chain(cloth).chain(tools).chain(supplies);
    let looks = decor::SHELF.iter().map(|s| several(s, "Tool"));
    let looks = looks.chain(decor::STRONG.iter().map(|s| (s.0, s.1, 1, "Tool")));
    let dyes = colors::SHELF.iter().map(|s| several(s, "Dye"));
    let shelf = shelf.chain(care).chain(fun).chain(looks).chain(dyes);
    let baits = fishing::SHELF.iter().map(|s| several(s, "Bait"));
    let shelf = shelf.chain(baits);
    let whistle = (pets::WHISTLE.0, pets::WHISTLE.1, 1, "Battle Pet");
    let shelf = shelf.chain([whistle]);
    let pantry = shelf.filter_map(|(id, price, count, what)| {
        let name = blocks::goods().iter().find(|g| g.id == id)?.name;
        Some(Good {
            id,
            name,
            what,
            count,
            price: u32::from(price),
        })
    });
    soil.into_iter()
        .chain(blocks)
        .chain(clothes)
        .chain(pantry)
        .filter(|g| g.price > 0)
        .filter(|g| {
            let text = format!("{} {} {}", g.name, g.what, abilities::told(g.id)).to_lowercase();
            words.iter().all(|w| text.contains(w.as_str()))
        })
        .collect()
}
fn item(raw: u16) -> ComfortResult<ItemId> {
    ItemId::new(raw.into()).ok_or_else(|| ComfortError::internal("item of a page"))
}

/// A page of the list. `told` is what became of the purchase before it.
fn items(
    (find, original): (&str, bool),
    page: usize,
    credits: i32,
    told: Option<String>,
) -> ComfortResult<Sheet> {
    let all = offered(find, original);
    let pages = all.len().div_ceil(ROWS).max(1);
    let page = page.min(pages - 1);
    let to = |page| Place::Items(find.into(), page, None);
    let mut s = Sheet::new("items", "Items", 18)?
        .when(told.is_some(), |s| {
            let told = told.unwrap_or_default();
            s.text(RichText::default().colored(told, TextColor::Green))
        })
        .text(RichText::new("You have ").colored(format!("{credits} gems"), TextColor::Yellow))
        .text(match find {
            "" => format!("{} items. Page {} of {pages}.", all.len(), page + 1),
            _ => format!(
                "{} items with \"{find}\". Page {} of {pages}.",
                all.len(),
                page + 1
            ),
        });
    for good in all.iter().skip(page * ROWS).take(ROWS) {
        let line = RichText::new(format!("{}  ", good.name)).colored(good.what, TextColor::Gray);
        let line = able(line, good.id);
        let buy = format!("Buy {} for {} gems", good.count, good.price);
        let again = Place::Items(find.into(), page, Some(good.id));
        s = s.with(|d| item_line(d, good.id, line)).button(
            &format!("buy.{}", good.id),
            &buy,
            Tone::Primary,
            Step::Go(again),
        );
    }
    let s = s
        .space()
        .when(page + 1 < pages, |s| {
            s.go("next", "Next page", to(page + 1))
        })
        .when(page > 0, |s| {
            s.go("previous", "Previous page", to(page - 1))
        })
        .write("find", "Name, or a word such as Shirt", 1, 30)
        .submit("search", "Search", Tone::Plain, "/find {find}")
        .when(!find.is_empty(), |s| {
            s.go("all", "All items", Place::Items(String::new(), 0, None))
        });
    Ok(s.back_to_profile())
}
/// Adds what an item does when it is worn.
fn able(line: RichText, raw: u16) -> RichText {
    match abilities::told(raw) {
        told if told.is_empty() => line,
        told => line.colored(format!("  {told}"), TextColor::Aqua),
    }
}
fn item_line(
    d: crate::dialogs::DialogBuilder,
    raw: u16,
    line: RichText,
) -> crate::dialogs::DialogBuilder {
    match item(raw) {
        Ok(item) => d.entry(item, line),
        Err(_) => d.text(line),
    }
}

/// What a player wears and could wear.
fn wardrobe(outfit: Outfit, owned: &[u16], page: usize) -> ComfortResult<Sheet> {
    let pages = owned.len().div_ceil(ROWS).max(1);
    let page = page.min(pages - 1);
    let mut s = Sheet::new("wardrobe", "Wardrobe", 32)?;
    for (slot, name) in blocks::SLOTS.iter().enumerate() {
        if let Some(cloth) = blocks::cloth(outfit[slot].into()) {
            let line = RichText::new(format!("{name}  ")).colored(cloth.name, TextColor::Green);
            let line = able(line, cloth.id);
            s = s.with(|d| item_line(d, cloth.id, line));
        }
    }
    s = s
        .when(outfit == Outfit::default(), |s| {
            s.text("You wear nothing special.")
        })
        .space()
        .when(owned.is_empty(), |s| {
            s.text("There are no clothes in your bag.")
        });
    for raw in owned.iter().skip(page * ROWS).take(ROWS) {
        let worn = outfit.contains(raw);
        let name = blocks::name((*raw).into()).unwrap_or_default();
        let (label, tone) = match worn {
            true => (format!("Take off {name}"), Tone::Plain),
            false => (format!("Wear {name}"), Tone::Primary),
        };
        let step = Step::Go(Place::Wardrobe(page, Some(*raw)));
        s = s.button(&format!("wear.{raw}"), &label, tone, step);
    }
    let s = s
        .space()
        .when(page + 1 < pages, |s| {
            s.go("next", "Next page", Place::Wardrobe(page + 1, None))
        })
        .when(page > 0, |s| {
            s.go("previous", "Previous page", Place::Wardrobe(page - 1, None))
        })
        .go("outfits", "Outfits", Place::Outfits)
        .go("shop", "Find clothes", Place::Items(String::new(), 0, None));
    Ok(s.types("back", "Back", Tone::Plain, "/profile"))
}

impl Connections {
    pub(super) fn owned_clothes(&self, state: &EngineState, slot: usize) -> Vec<u16> {
        let player = self
            .here(state, slot)
            .and_then(|(id, _)| state.players.get(&id));
        let Some(player) = player else {
            return Vec::new();
        };
        let held = player.inventory.slots().iter().flatten();
        let raw = held.filter_map(|s| u16::try_from(s.item_id.get()).ok());
        raw.filter(|raw| blocks::cloth((*raw).into()).is_some())
            .collect()
    }

    /// Clothes that were stored and are still in the bag.
    pub(super) fn outfit_of(&self, account: AccountId, bag: &store::Bag) -> Outfit {
        let owned = |raw: u16| bag.iter().any(|(id, _)| *id == raw);
        let mut outfit = self.hub.looks.newest().of(account);
        for (slot, raw) in outfit.iter_mut().enumerate() {
            let fits = blocks::cloth((*raw).into()).is_some_and(|c| usize::from(c.slot) == slot);
            if !fits || !owned(*raw) {
                *raw = 0;
            }
        }
        outfit
    }

    /// Puts something on, or takes it off if it is worn. Everyone sees it at once.
    pub(super) fn wear(&mut self, state: &EngineState, slot: usize, raw: u32) -> ComfortResult<()> {
        let cloth = blocks::cloth(raw).filter(|_| self.ledger.sells_blocks());
        let cloth = cloth.ok_or_else(|| ComfortError::validation("nobody can wear that"))?;
        if !self.owned_clothes(state, slot).contains(&cloth.id) {
            return Err(ComfortError::not_found("you do not have that"));
        }
        let missing = || ComfortError::not_found("player");
        let account = self.writers[slot].ok_or_else(missing)?;
        let mut outfit = self.worn[slot];
        let place = &mut outfit[usize::from(cloth.slot)];
        *place = if *place == cloth.id { 0 } else { cloth.id };
        self.dress(state, slot, account, outfit)
    }

    /// Wears exactly this. All of it has to be in the bag.
    pub(super) fn dress(
        &mut self,
        state: &EngineState,
        slot: usize,
        account: AccountId,
        outfit: Outfit,
    ) -> ComfortResult<()> {
        let missing = || ComfortError::not_found("player");
        let (player, world) = self.here(state, slot).ok_or_else(missing)?;
        self.worn[slot] = outfit;
        let mut next = self.hub.looks.newest().clone();
        next.set(account, outfit);
        let then = Follow {
            account: Some(account),
            ..Follow::default()
        };
        self.hub.looks.change(next, then)?;
        let mood = self.mood(slot);
        for look in crate::logon::dressed(player.get() as u32, &outfit, &mood) {
            self.show(state, &world, &look);
        }
        self.show_pet(state, slot);
        Ok(())
    }

    /// Takes off what is no longer in the bag, for example after a trade.
    pub(super) fn undress(&mut self, state: &EngineState, slot: usize) {
        let owned = self.owned_clothes(state, slot);
        let mut outfit = self.worn[slot];
        outfit.iter_mut().for_each(|raw| {
            if !owned.contains(raw) {
                *raw = 0;
            }
        });
        let who = self.writers[slot].zip(self.here(state, slot));
        let Some((account, (player, world))) = who.filter(|_| outfit != self.worn[slot]) else {
            return;
        };
        self.worn[slot] = outfit;
        let mut next = self.hub.looks.newest().clone();
        next.set(account, outfit);
        // If this is not stored, the next entry leaves out what is gone all the same.
        let _ = self.hub.looks.change(
            next,
            Follow {
                account: Some(account),
                ..Follow::default()
            },
        );
        let mood = self.mood(slot);
        for look in crate::logon::dressed(player.get() as u32, &outfit, &mood) {
            self.show(state, &world, &look);
        }
    }

    /// Does what a page of this module asks for, then draws it as it is now.
    pub(super) async fn wares(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        place: &Place,
    ) -> ComfortResult<Option<Sheet>> {
        if !matches!(
            place,
            Place::Items(..) | Place::Wardrobe(..) | Place::Fish(_) | Place::Pets(_)
        ) {
            return Ok(None);
        }
        if !self.ledger.sells_blocks() {
            return Err(ComfortError::not_found("this is switched off"));
        }
        if let Place::Pets(page) = place {
            return self.pets(state, slot, account, page).await.map(Some);
        }
        if let Place::Fish(sells) = place {
            return self.sell_fish(state, account, *sells).await.map(Some);
        }
        if let Place::Wardrobe(page, change) = place {
            if let Some(raw) = change {
                self.wear(state, slot, (*raw).into())?;
            }
            let owned = self.owned_clothes(state, slot);
            return wardrobe(self.worn[slot], &owned, *page).map(Some);
        }
        let Place::Items(find, page, bought) = place else {
            return Ok(None);
        };
        let original = self.ledger.sells_original();
        let mut told = None;
        if let Some(raw) = bought {
            let good = offered("", original).into_iter().find(|g| g.id == *raw);
            let good = good.ok_or_else(|| ComfortError::not_found("this is not for sale"))?;
            let (player, _) = self
                .here(state, slot)
                .ok_or_else(|| ComfortError::not_found("player"))?;
            let order = (good.name, (good.id, good.count), good.price);
            let shop = &mut self.shops[slot];
            told = Some(
                shop.buy(
                    &self.ledger,
                    &mut self.unconfirmed,
                    state,
                    (account, player),
                    order,
                )
                .await?,
            );
        }
        items((find, original), *page, self.shops[slot].credits, told).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searching_takes_every_word_and_kind() {
        let names = |find| goods(find).iter().map(|g| g.name).collect::<Vec<_>>();
        assert_eq!(
            names("wooden background"),
            ["Wooden Background", "Wooden Window"]
        );
        assert_eq!(names("DIRT"), ["Dirt"]);
        assert!(names("nothing like this").is_empty());
        assert_eq!(goods("").len(), blocks::all().len() + 2);
    }

    #[test]
    fn pages_fit_and_do_not_run_past_the_end() {
        for page in [0, 3, 999] {
            let sheet = items(("", false), page, 85, Some("Bought".into())).unwrap();
            let (dialog, _) = sheet.finish().unwrap();
            let bought = dialog
                .buttons()
                .filter(|b| b.action.starts_with("buy."))
                .count();
            assert!((1..=ROWS).contains(&bought), "{bought}");
        }
        let (dialog, _) = items(("zzz", false), 0, 0, None).unwrap().finish().unwrap();
        assert!(dialog.buttons().any(|b| b.action == "all"));
        assert!(wardrobe(Outfit::default(), &[], 5)
            .unwrap()
            .finish()
            .is_ok());
    }
}
