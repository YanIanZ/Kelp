//! Vending machines. The owner of a world sells one kind of item for World Locks, also while away.
//! DigiVends can be found from every world with `/shops`.
use super::cards::{act, card, item, View};
use super::signs::{Sign, Words};
use super::*;
use crate::building;
use crate::dialogs::{Button, ButtonKind, Dialog, NoticeKind, Tone, Values};
use crate::text::{format, RichText, TextColor};
use serde::{Deserialize, Serialize};

pub(super) const VENDING: u32 = 2978;
pub(super) const DIGIVEND: u32 = 9268;
/// Gems for turning the first into the second, which is what the second costs more.
pub(super) const UPGRADE: u64 = 100;
/// As much as a container holds of one item.
pub(super) const STOCK: u32 = 20 * ledger::CAPACITY;
/// Items in one pack, because more would never fit into a bag.
const PACK: u32 = ledger::CAPACITY;
/// World Locks for one item. More would not fit into a bag.
const DEAREST: u64 = 20_000;
/// Sales that the owner can read about.
const SALES: usize = 10;

/// Some items for some World Locks. One of both is always 1. Buyers name what they were shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Offer {
    /// Zero for an empty machine.
    pub raw: u32,
    pub pack: u32,
    /// World Locks. Zero if it is not for sale. Machines of before had gems under another name,
    /// so those are not for sale until they get a new price.
    #[serde(default, rename = "locks")]
    pub price: u64,
}
impl Offer {
    /// From the number that the owner types and the box that is ticked.
    fn typed(raw: u32, number: u64, per_item: bool) -> Self {
        let (pack, price) = match (number, per_item) {
            (0, _) => (1, 0),
            (n, true) => (1, n),
            (n, false) => (u32::try_from(n).unwrap_or(u32::MAX), 1),
        };
        Self { raw, pack, price }
    }
    /// A number of World Locks for an item, and not of items for a World Lock.
    fn per_item(&self) -> bool {
        self.pack <= 1 && self.price > 1
    }
    pub fn line(&self) -> String {
        format!(
            "{} for {}",
            called(self.raw, self.pack),
            wealth::called(self.price)
        )
    }
}

fn called(raw: u32, count: u32) -> String {
    let name = blocks::name(raw).unwrap_or("item".into());
    format!("{count} {name}")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Sale {
    /// Of the buyer at that time.
    pub name: String,
    pub count: u32,
    pub locks: u64,
    pub at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Vend {
    /// What it sells stays when it is sold out, so that it only needs to be filled again.
    pub offer: Offer,
    pub stock: u32,
    /// World Locks that wait in the machine until the owner takes them.
    #[serde(default)]
    pub kept: u64,
    /// The oldest first. Sales for gems, from before, are not among them.
    #[serde(default, rename = "sales_for_locks")]
    pub sales: Vec<Sale>,
    #[serde(default, rename = "sold_for_locks")]
    pub sold: u64,
    #[serde(default, rename = "earned_locks")]
    pub earned: u64,
}

/// What somebody does with a machine. It is applied to what is there by then.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    Stock(u32, u32),
    Empty,
    /// Takes the World Locks out.
    Collect,
    Price(Offer),
    Upgrade,
    /// How many packs, by whom, and when.
    Buy(Offer, u32, String, u64),
}

impl Vend {
    pub fn sells(&self) -> bool {
        self.offer.price > 0 && self.offer.raw != 0 && self.stock >= self.offer.pack
    }
    /// What clients draw: the item, and its price or how many there are for one.
    pub fn shown(&self) -> (u32, i32) {
        let Offer { raw, pack, price } = self.offer;
        if self.stock == 0 || (price > 0 && !self.sells()) {
            return (0, 0);
        }
        let (pack, price) = (i64::from(pack.max(1)), price as i64);
        let rate = match price {
            0 => 0,
            _ if price % pack == 0 => price / pack,
            _ if pack % price == 0 => -(pack / price),
            // Neither is a whole number. The page tells it.
            _ => 0,
        };
        (raw, i32::try_from(rate).unwrap_or(0))
    }
    /// After this many of an item were added.
    pub fn stocked(&self, raw: u32, count: u32) -> ComfortResult<Self> {
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        if self.stock > 0 && self.offer.raw != raw {
            return refuse("Empty the machine before you sell something else.");
        }
        if count == 0 {
            return refuse("There is nothing to put in.");
        }
        if self.stock + count > STOCK {
            return refuse("The machine cannot hold that many.");
        }
        let mut next = self.clone();
        if self.offer.raw != raw {
            next.offer = Offer {
                raw,
                pack: 1,
                price: 0,
            };
        }
        next.stock += count;
        Ok(next)
    }
    pub fn priced(&self, offer: Offer) -> ComfortResult<Self> {
        if self.offer.raw == 0 || self.offer.raw != offer.raw {
            return Err(ComfortError::conflict("The machine changed. Look again."));
        }
        let one = offer.pack == 1 || offer.price == 1;
        if !one || !(1..=PACK).contains(&offer.pack) || offer.price > DEAREST {
            return Err(ComfortError::validation("This price is not possible."));
        }
        if offer.pack > self.stock.max(1) {
            let text = "You don't have enough in there for anyone to buy at that price!";
            return Err(ComfortError::conflict(text));
        }
        Ok(Self {
            offer,
            ..self.clone()
        })
    }
    /// After a sale, with the number of items and World Locks.
    pub fn after_sale(
        &self,
        (shown, packs): (Offer, u32),
        name: String,
        at: u64,
    ) -> ComfortResult<(Self, u32, u64)> {
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        if self.offer != shown {
            return refuse("The offer changed. Look again.");
        }
        if shown.price == 0 || shown.raw == 0 {
            return refuse("This machine is out of order.");
        }
        let count = shown
            .pack
            .checked_mul(packs)
            .filter(|n| (1..=PACK).contains(n));
        let Some(count) = count else {
            return refuse("You don't have room for that many.");
        };
        if count > self.stock {
            return refuse("There aren't enough available to fulfill your order!");
        }
        let locks = shown.price * u64::from(packs);
        let mut next = self.clone();
        next.stock -= count;
        next.sold += u64::from(count);
        next.earned += locks;
        next.sales.push(Sale {
            name,
            count,
            locks,
            at,
        });
        let more = next.sales.len().saturating_sub(SALES);
        next.sales.drain(..more);
        Ok((next, count, locks))
    }
}

/// For the owner and co-owners.
fn manage(raw: u32, vend: &Vend, held: u32, now: u64) -> ComfortResult<Dialog> {
    let Offer {
        raw: what,
        pack,
        price,
    } = vend.offer;
    let name = blocks::name(raw).unwrap_or("Machine".into());
    let mut new = card("card.vend", &name, raw)?;
    if what == 0 {
        new = new
            .text("This machine is empty.")
            .text("Use an item from your backpack on it to put that in.");
    } else {
        let stock = match vend.stock {
            0 => format!(
                "It is sold out of {}.",
                blocks::name(what).unwrap_or("this".into())
            ),
            n => format!("The machine contains a total of {}", called(what, n)),
        };
        new = new.entry(item(what)?, stock);
        new = match price {
            0 => new.text("Not currently for sale!"),
            _ => new
                .text("For a cost of:")
                .entry(item(wealth::WORLD)?, format!("{price} x World Lock"))
                .text("You will get:")
                .entry(
                    item(what)?,
                    format!("{pack} x {}", blocks::name(what).unwrap_or_default()),
                ),
        };
        if vend.stock > 0 {
            new = new.push_button(act("empty", "Empty the machine", Tone::Plain));
        }
        if held > 0 && vend.stock < STOCK {
            let label = format!("Add some of your {held}");
            new = new.push_button(act("add", &label, Tone::Plain));
        }
        let number = match vend.offer.per_item() {
            _ if price == 0 => 0,
            true => price as i64,
            false => pack.into(),
        };
        let per_item = vend.offer.per_item();
        new = new
            .spacer()
            .text(format!("({name} will not function when price is set to 0)"))
            .number("price", "Price", number, 0, DEAREST as i64)
            .toggle("per_item", "World Locks per Item", per_item)
            .toggle("per_lock", "Items per World Lock", !per_item)
            .push_button(Button::new("save", "Update", ButtonKind::Submit).by_default());
    }
    if vend.kept > 0 {
        let label = format!("Collect {}", wealth::called(vend.kept));
        new = new
            .spacer()
            .push_button(act("collect", &label, Tone::Primary));
    }
    if vend.sold > 0 {
        let row = |s: &Sale| {
            let ago = format::duration(now.saturating_sub(s.at));
            let locks = wealth::called(s.locks);
            format!("{}: {} for {locks}, {ago} ago", s.name, s.count)
        };
        new = new
            .spacer()
            .header("Sales")
            .text(format!(
                "{} sold for {}.",
                vend.sold,
                wealth::called(vend.earned)
            ))
            .list(vend.sales.iter().rev().map(row));
    }
    if raw == VENDING {
        new = new
            .spacer()
            .text(format!("Upgrade to a DigiVend Machine for {UPGRADE} Gems. Everyone can find it with /shops."))
            .push_button(act("upgrade", "Upgrade to DigiVend", Tone::Plain));
    }
    new.close_button("Close").build()
}

/// For everyone else.
fn counter(raw: u32, vend: &Vend, locks: u64) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).unwrap_or("Machine".into());
    let new = card("card.vend", &name, raw)?;
    let Offer {
        raw: what,
        pack,
        price,
    } = vend.offer;
    if what == 0 || price == 0 {
        return new
            .text("This machine is out of order.")
            .close_button("Close")
            .build();
    }
    let new = new
        .text("For a cost of:")
        .entry(item(wealth::WORLD)?, format!("{price} x World Lock"))
        .text("You will get:")
        .entry(
            item(what)?,
            format!("{pack} x {}", blocks::name(what).unwrap_or_default()),
        );
    if !vend.sells() {
        return new
            .notice(NoticeKind::Warning, "Sold out. The owner has to fill it.")
            .close_button("Close")
            .build();
    }
    let have = wealth::called(locks);
    let new = new.text(format!("{} left. You have {have}.", vend.stock));
    let most = u64::from((vend.stock / pack).min(PACK / pack)).min(locks / price);
    if most == 0 {
        return new
            .text("You can't afford that yet.")
            .close_button("Close")
            .build();
    }
    let label = match pack {
        1 => "How many would you like to buy?",
        _ => "For how many World Locks would you like to buy?",
    };
    new.number("packs", label, 1, 1, most as i64)
        .push_button(Button::new("buy", "Buy", ButtonKind::Submit).by_default())
        .close_button("Close")
        .build()
}

fn confirm(offer: Offer, packs: u32) -> ComfortResult<Dialog> {
    let count = offer.pack.saturating_mul(packs);
    let locks = offer.price.saturating_mul(packs.into());
    card("card.pay", "Purchase Confirmation", 1366)?
        .text(RichText::default().colored("You'll give:", TextColor::Red))
        .entry(item(wealth::WORLD)?, wealth::called(locks))
        .text(RichText::default().colored("You'll get:", TextColor::Green))
        .entry(item(offer.raw)?, called(offer.raw, count))
        .text("Are you sure you want to make this purchase?")
        .push_button(act("pay", "OK", Tone::Primary))
        .close_button("Cancel")
        .build()
}

fn filling(raw: u32, most: u32) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).unwrap_or("this".into());
    card("card.stock", &format!("Sell {name}"), raw)?
        .number("count", "How many to put in?", most.into(), 1, most.into())
        .push_button(Button::new("stock", "Put in", ButtonKind::Submit).tone(Tone::Primary))
        .close_button("Cancel")
        .build()
}

impl Connections {
    pub(super) fn show_vend(
        &mut self,
        state: &EngineState,
        slot: usize,
        place: Sign,
        vend: Vend,
        manages: bool,
    ) {
        let dialog = if manages {
            let held = match vend.offer.raw {
                0 => 0,
                raw => self.held(state, slot, raw),
            };
            manage(place.raw, &vend, held, ledger::now_ms())
        } else {
            counter(place.raw, &vend, self.locks(state, slot).total())
        };
        self.show_card(slot, dialog, View::Vend(place, vend));
    }

    /// Shows the machine again if it sells something else than `shown` by now.
    pub(super) async fn offer_again(
        &mut self,
        state: &EngineState,
        slot: usize,
        place: &Sign,
        shown: Offer,
    ) {
        let words = self.ledger.words(&place.world, place.place).await;
        if let Some(Words::Vend(vend)) = words {
            if vend.offer != shown {
                self.show_vend(state, slot, place.clone(), vend, false);
            }
        }
    }

    /// Somebody who may do that uses an item on a machine.
    pub(super) fn ask_to_fill(&mut self, state: &EngineState, slot: usize, place: Sign, raw: u32) {
        let held = self.held(state, slot, raw).max(1);
        self.show_card(slot, filling(raw, held), View::Filling(place, raw));
    }

    /// A button on the page of a machine.
    pub(super) async fn answer_vend(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        (place, vend): (Sign, Vend),
        (action, values): (&str, &Values),
    ) -> ComfortResult<()> {
        let number = |name| values.number(name).ok();
        let act = match action {
            "buy" => {
                let packs = number("packs").and_then(|n| u32::try_from(n).ok());
                let packs = packs.unwrap_or(0);
                let dialog = confirm(vend.offer, packs);
                self.show_card(slot, dialog, View::Paying(place, vend.offer, packs));
                return Ok(());
            }
            "add" => {
                self.ask_to_fill(state, slot, place, vend.offer.raw);
                return Ok(());
            }
            "save" => {
                let price = number("price").and_then(|n| n.try_into().ok());
                let on = |name| values.toggle(name).unwrap_or(false);
                let before = vend.offer.per_item();
                // Clients do not untick one box for the other, so the newly ticked one counts.
                let per_item = match (on("per_item"), on("per_lock")) {
                    (true, true) => !before,
                    (false, false) => before,
                    (per_item, _) => per_item,
                };
                let typed = Offer::typed(vend.offer.raw, price.unwrap_or(u64::MAX), per_item);
                Act::Price(typed)
            }
            "collect" => Act::Collect,
            "empty" => Act::Empty,
            "upgrade" => Act::Upgrade,
            _ => return Ok(()),
        };
        self.change_vend(state, slot, account, place, act).await
    }

    pub(super) async fn change_vend(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
        act: Act,
    ) -> ComfortResult<()> {
        let away = || ComfortError::conflict("You are too far away.");
        let (player, here) = self.here(state, slot).ok_or_else(away)?;
        let body = state.players.get(&player).ok_or_else(away)?.body;
        let (x, y) = place.place;
        if here != place.world || !building::within_reach(body, x, y) {
            return Err(away());
        }
        // What was offered in a trade must not vanish meanwhile.
        if self.deal_of(account).is_some() {
            return Err(ComfortError::conflict("Finish your trade first."));
        }
        if matches!(act, Act::Buy(..)) {
            self.hub.may_trade(account, ledger::now_ms())?;
        }
        let bought = match &act {
            Act::Buy(offer, packs, ..) => Some((offer.raw, offer.pack * packs)),
            _ => None,
        };
        let at = (place.place, place.raw);
        let done = self.ledger.vend_later(account, &here, at, act).await?;
        if let Some(map) = state.worlds.get_mut(&here) {
            map.set_tile(x, y, done.cell)?;
        }
        let there = signs::attachment(done.cell.fg_raw, &Words::Vend(done.vend));
        let sold_in = here.clone();
        let tile = tools::Change::Tile {
            world: here,
            place: place.place,
            frame: tools::tile_frame(x, y, done.cell, Some(&there)),
            experience: 0,
            seen: Vec::new(),
        };
        self.sync(state, account).await?;
        let purse = tools::Change::Purse(self.shops[slot].credits);
        let answer = tools::Change::Answer(done.answer);
        let mut all = vec![(account, tile), (account, purse), (account, answer)];
        if let (Some((owner, _)), Some((raw, count))) = (&done.owner, bought) {
            let deed = |deed| tools::Change::Deed(sold_in.clone(), deed);
            all.push((account, deed(missions::Deed::Bought(raw, count))));
            all.push((*owner, deed(missions::Deed::Sold(raw, count))));
        }
        if let Some((owner, text)) = done.owner {
            all.push((owner, tools::Change::Answer(text)));
        }
        let ticket = done.ticket;
        let all = all.into_iter().map(|(account, change)| tools::Unconfirmed {
            ticket,
            account,
            change,
        });
        self.unconfirmed.extend(all);
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};

    pub fn offer(raw: u32, pack: u32, price: u64) -> Offer {
        Offer { raw, pack, price }
    }

    #[test]
    fn a_machine_sells_whole_packs_at_the_price_that_was_shown() {
        let empty = Vend::default();
        assert_eq!(empty.shown(), (0, 0));
        let vend = empty.stocked(2, 10).unwrap();
        assert!(!vend.sells() && vend.shown() == (2, 0));
        assert!(vend.stocked(10, 1).is_err() && vend.stocked(2, STOCK).is_err());
        assert!(vend.priced(offer(10, 1, 1)).is_err());
        for bad in [
            offer(2, 0, 1),
            offer(2, 201, 1),
            offer(2, 4, 6),
            offer(2, 11, 1),
            offer(2, 1, DEAREST + 1),
        ] {
            assert!(vend.priced(bad).is_err());
        }
        let shown = offer(2, 4, 1);
        let vend = vend.priced(shown).unwrap();
        let buy = |vend: &Vend, shown, packs| vend.after_sale((shown, packs), "B".into(), 5);
        for (bad, packs) in [
            (offer(2, 1, 4), 1),
            (shown, 0),
            (shown, 3),
            (shown, u32::MAX),
        ] {
            assert!(buy(&vend, bad, packs).is_err());
        }
        let (left, count, locks) = buy(&vend, shown, 2).unwrap();
        assert_eq!((left.stock, count, locks), (2, 8, 2));
        assert_eq!((left.sold, left.earned, left.sales.len()), (8, 2, 1));
        // Not enough for a pack. It still knows what it sold.
        assert!(!left.sells() && left.shown() == (0, 0) && left.offer == shown);
        let again = left.stocked(2, 2).unwrap();
        assert!(again.sells());
        assert!(again.priced(offer(2, 1, 0)).unwrap().shown() == (2, 0));
    }

    #[test]
    fn machines_of_before_are_not_for_sale_until_they_get_a_new_price() {
        let old = r#"{"offer":{"raw":2,"pack":4,"price":60},"stock":9,
            "sales":[{"name":"B","count":4,"gems":60,"at":1}],"sold":4,"earned":60}"#;
        let vend: Vend = serde_json::from_str(old).unwrap();
        assert_eq!((vend.stock, vend.offer.raw, vend.offer.price), (9, 2, 0));
        assert!(!vend.sells() && vend.sales.is_empty() && vend.earned == 0);
        let vend = vend.priced(Offer::typed(2, 3, true)).unwrap();
        let again = serde_json::from_str(&serde_json::to_string(&vend).unwrap());
        assert_eq!(again.ok(), Some(vend));
        assert_eq!(Offer::typed(2, 3, false), offer(2, 3, 1));
        assert_eq!(Offer::typed(2, 0, false), offer(2, 1, 0));
    }

    #[test]
    fn clients_get_a_price_or_a_rate_that_is_true() {
        let vend = Vend {
            offer: offer(2, 1, 5),
            stock: 200,
            ..Vend::default()
        };
        assert_eq!(vend.shown(), (2, 5));
        let vend = Vend {
            offer: offer(2, 10, 1),
            ..vend
        };
        assert_eq!(vend.shown(), (2, -10));
        let words = Words::Vend(vend.clone());
        let (flag, bytes) = signs::attachment(VENDING, &words);
        assert_eq!(flag, 0x0041_0000);
        assert_eq!(bytes, [24, 2, 0, 0, 0, 0xf6, 0xff, 0xff, 0xff]);
        let bare = signs::attachment(VENDING, &Words::Vend(Vend::default()));
        assert_eq!(bare, (0x0001_0000, vec![24, 0, 0, 0, 0, 0, 0, 0, 0]));
        // A copy of a world has no goods.
        let mut detail = words.detail();
        let Some(Words::Vend(copy)) = Words::read(&detail) else {
            panic!("no machine");
        };
        assert_eq!((copy.stock, copy.offer), (0, vend.offer));
        detail.container = crate::base::ContainerId::new(5);
        assert_eq!(Words::read(&detail), Some(words));
    }

    #[test]
    fn pages_show_the_price_and_keep_names_for_the_owner() {
        let vend = Vend {
            offer: offer(2, 5, 1),
            stock: 12,
            kept: 1,
            ..Vend::default()
        };
        let vend = vend
            .after_sale((vend.offer, 1), "Bravo".into(), 1)
            .unwrap()
            .0;
        let draw = |d: ComfortResult<Dialog>| NativeRenderer.render(&d.unwrap(), "t").unwrap();
        let own = draw(manage(VENDING, &vend, 3, 60_001));
        assert!(own.contains("a total of 7 Dirt") && own.contains("Bravo: 5 for 1 World Lock,"));
        assert!(own.contains("upgrade") && own.contains("Add some of your 3"));
        assert!(own.contains("Collect 1 World Lock"), "{own}");
        assert!(own.contains("5 x Dirt"), "{own}");
        assert!(!draw(manage(DIGIVEND, &vend, 0, 1)).contains("upgrade"));
        let other = draw(counter(VENDING, &vend, 3));
        assert!(other.contains("1 x World Lock") && other.contains("5 x Dirt"));
        assert!(
            other.contains("packs") && !other.contains("Bravo") && !other.contains("Collect"),
            "{other}"
        );
        assert!(!draw(counter(VENDING, &vend, 0)).contains("packs"));
        assert!(draw(counter(VENDING, &Vend::default(), 9)).contains("out of order"));
        let sure = draw(confirm(vend.offer, 1));
        assert!(
            sure.contains("Purchase Confirmation")
                && sure.contains("1 World Lock")
                && sure.contains("5 Dirt")
        );
    }
}
