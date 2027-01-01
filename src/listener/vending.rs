//! Vending machines. The owner of a world sells one kind of item for gems, also while away.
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
/// Gems for one pack.
const DEAREST: u64 = 100_000;
/// Sales that the owner can read about.
const SALES: usize = 10;

/// A pack and its price. Buyers name what they were shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Offer {
    /// Zero for an empty machine.
    pub raw: u32,
    pub pack: u32,
    /// Zero if it is not for sale.
    pub price: u64,
}
impl Offer {
    pub fn line(&self) -> String {
        format!("{} for {} gems", called(self.raw, self.pack), self.price)
    }
    /// How it compares with the store, if that sells it.
    fn compared(&self) -> Option<String> {
        let (count, gems) = wardrobe::store_price(self.raw)?;
        let here = self.price * u64::from(count) * 100;
        let there = u64::from(gems) * u64::from(self.pack.max(1));
        let what = match here / there.max(1) {
            100 => "the same price".to_owned(),
            n if n < 100 => format!("{}% cheaper here", 100 - n),
            n => format!("{}% more here", n - 100),
        };
        Some(format!(
            "Kelp Supply sells {count} for {gems} gems: {what}."
        ))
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
    pub gems: u64,
    pub at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Vend {
    /// What it sells stays when it is sold out, so that it only needs to be filled again.
    pub offer: Offer,
    pub stock: u32,
    /// The oldest first.
    pub sales: Vec<Sale>,
    pub sold: u64,
    pub earned: u64,
}

/// What somebody does with a machine. It is applied to what is there by then.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    Stock(u32, u32),
    Empty,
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
        if !(1..=PACK).contains(&offer.pack) || offer.price > DEAREST {
            return Err(ComfortError::validation("This price is not possible."));
        }
        Ok(Self {
            offer,
            ..self.clone()
        })
    }
    /// After a sale, with the number of items and gems.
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
        let gems = shown.price * u64::from(packs);
        let mut next = self.clone();
        next.stock -= count;
        next.sold += u64::from(count);
        next.earned += gems;
        next.sales.push(Sale {
            name,
            count,
            gems,
            at,
        });
        let more = next.sales.len().saturating_sub(SALES);
        next.sales.drain(..more);
        Ok((next, count, gems))
    }
}

/// For the owner and co-owners.
fn manage(raw: u32, vend: &Vend, held: u32, now: u64) -> ComfortResult<Dialog> {
    let Offer {
        raw: what,
        pack,
        price,
    } = vend.offer;
    let mut new = card(
        "card.vend",
        &blocks::name(raw).unwrap_or("Machine".into()),
        raw,
    )?;
    if what == 0 {
        new = new
            .text("This machine is empty.")
            .text("Use an item from your backpack on it to put that in.");
    } else {
        let stock = match vend.stock {
            0 => format!(
                "{} is sold out",
                blocks::name(what).unwrap_or("This".into())
            ),
            n => format!("{} in stock", called(what, n)),
        };
        new = new.entry(item(what)?, stock);
        new = match (price, vend.sells()) {
            (0, _) => new.notice(NoticeKind::Warning, "Not for sale until you set a price."),
            (_, false) => new.notice(NoticeKind::Warning, "Fill it, or nobody can buy a pack."),
            _ => new.text(format!("It sells {}.", vend.offer.line())),
        };
        if let Some(line) = vend.offer.compared().filter(|_| price > 0) {
            new = new.text(line);
        }
        if held > 0 && vend.stock < STOCK {
            let label = format!("Add some of your {held}");
            new = new.push_button(act("add", &label, Tone::Primary));
        }
        if vend.stock > 0 {
            new = new.push_button(act("empty", "Take back what fits", Tone::Plain));
        }
        let (pack, price) = (i64::from(pack), price as i64);
        new = new
            .spacer()
            .number("pack", "Items in a pack", pack, 1, PACK.into())
            .number(
                "price",
                "Gems for a pack, 0 to stop",
                price,
                0,
                DEAREST as i64,
            )
            .push_button(Button::new("save", "Update", ButtonKind::Submit).by_default());
    }
    if vend.sold > 0 {
        let row = |s: &Sale| {
            let ago = format::duration(now.saturating_sub(s.at));
            format!("{}: {} for {} gems, {ago} ago", s.name, s.count, s.gems)
        };
        new = new
            .spacer()
            .header("Sales")
            .text(format!(
                "{} sold for {} gems. The owner of the world got them at once.",
                vend.sold, vend.earned
            ))
            .list(vend.sales.iter().rev().map(row));
    }
    if raw == VENDING {
        let label = format!("Upgrade to a DigiVend for {UPGRADE} gems");
        new = new
            .spacer()
            .text("Everyone can find a DigiVend with /shops, from every world.")
            .push_button(act("upgrade", &label, Tone::Plain));
    }
    new.close_button("Close").build()
}

/// For everyone else.
fn counter(raw: u32, vend: &Vend, gems: u64) -> ComfortResult<Dialog> {
    let new = card(
        "card.vend",
        &blocks::name(raw).unwrap_or("Machine".into()),
        raw,
    )?;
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
    let mut new = new.entry(item(what)?, vend.offer.line());
    if let Some(line) = vend.offer.compared() {
        new = new.text(line);
    }
    if !vend.sells() {
        return new
            .notice(NoticeKind::Warning, "Sold out. The owner has to fill it.")
            .close_button("Close")
            .build();
    }
    new = new.text(format!("{} left. You have {gems} gems.", vend.stock));
    let most = u64::from((vend.stock / pack).min(PACK / pack)).min(gems / price);
    if most == 0 {
        return new
            .text("You cannot afford a pack yet.")
            .close_button("Close")
            .build();
    }
    new.number(
        "packs",
        "How many packs would you like to buy?",
        1,
        1,
        most as i64,
    )
    .push_button(Button::new("buy", "Buy", ButtonKind::Submit).by_default())
    .close_button("Close")
    .build()
}

fn confirm(offer: Offer, packs: u32) -> ComfortResult<Dialog> {
    let count = offer.pack.saturating_mul(packs);
    let gems = offer.price.saturating_mul(packs.into());
    card("card.pay", "Purchase Confirmation", 1366)?
        .text(RichText::default().colored("You'll give:", TextColor::Red))
        .text(format!("{gems} Gems"))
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
            let gems = u64::try_from(self.shops[slot].credits).unwrap_or(0);
            counter(place.raw, &vend, gems)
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
            "save" => Act::Price(Offer {
                raw: vend.offer.raw,
                pack: number("pack").and_then(|n| n.try_into().ok()).unwrap_or(0),
                price: number("price")
                    .and_then(|n| n.try_into().ok())
                    .unwrap_or(u64::MAX),
            }),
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
            self.sync(state, owner).await?;
            if let Some(i) = self.slot_of(owner) {
                all.push((owner, tools::Change::Purse(self.shops[i].credits)));
                all.push((owner, tools::Change::Answer(text)));
            }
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
        for bad in [offer(2, 0, 1), offer(2, 201, 1), offer(2, 1, DEAREST + 1)] {
            assert!(vend.priced(bad).is_err());
        }
        let shown = offer(2, 4, 6);
        let vend = vend.priced(shown).unwrap();
        let buy = |vend: &Vend, shown, packs| vend.after_sale((shown, packs), "B".into(), 5);
        for (bad, packs) in [
            (offer(2, 4, 5), 1),
            (shown, 0),
            (shown, 3),
            (shown, u32::MAX),
        ] {
            assert!(buy(&vend, bad, packs).is_err());
        }
        let (left, count, gems) = buy(&vend, shown, 2).unwrap();
        assert_eq!((left.stock, count, gems), (2, 8, 12));
        assert_eq!((left.sold, left.earned, left.sales.len()), (8, 12, 1));
        // Not enough for a pack. It still knows what it sold.
        assert!(!left.sells() && left.shown() == (0, 0) && left.offer == shown);
        let again = left.stocked(2, 2).unwrap();
        assert!(again.sells());
        assert!(again.priced(offer(2, 4, 0)).unwrap().shown() == (2, 0));
    }

    #[test]
    fn clients_get_a_price_or_a_rate_that_is_true() {
        let shows = |pack, price| {
            let vend = Vend {
                offer: offer(2, pack, price),
                stock: 200,
                ..Vend::default()
            };
            vend.shown()
        };
        assert_eq!(shows(1, 5), (2, 5));
        assert_eq!(shows(4, 8), (2, 2));
        assert_eq!(shows(10, 1), (2, -10));
        assert_eq!(shows(10, 5), (2, -2));
        assert_eq!(shows(3, 5), (2, 0));
        let vend = Vend {
            offer: offer(2, 10, 1),
            stock: 200,
            ..Vend::default()
        };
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
        let mut vend = Vend {
            offer: offer(2, 5, 10),
            stock: 12,
            ..Vend::default()
        };
        vend = vend
            .after_sale((vend.offer, 1), "Bravo".into(), 1)
            .unwrap()
            .0;
        let draw = |d: ComfortResult<Dialog>| NativeRenderer.render(&d.unwrap(), "t").unwrap();
        let own = draw(manage(VENDING, &vend, 3, 60_001));
        assert!(own.contains("7 Dirt in stock") && own.contains("Bravo: 5 for 10 gems"));
        assert!(own.contains("upgrade") && own.contains("Add some of your 3"));
        assert!(!draw(manage(DIGIVEND, &vend, 0, 1)).contains("upgrade"));
        let other = draw(counter(VENDING, &vend, 100));
        // The store sells 10 for 10, so 5 for 10 are twice as much.
        assert!(other.contains("5 Dirt for 10 gems") && other.contains("100% more here"));
        assert!(
            other.contains("packs") && !other.contains("Bravo"),
            "{other}"
        );
        assert!(!draw(counter(VENDING, &vend, 9)).contains("packs"));
        assert!(draw(counter(VENDING, &Vend::default(), 9)).contains("out of order"));
        let sure = draw(confirm(vend.offer, 1));
        assert!(
            sure.contains("Purchase Confirmation")
                && sure.contains("|10 Gems|")
                && sure.contains("5 Dirt")
        );
    }
}
