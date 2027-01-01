//! Blocks that hold goods: display blocks, shelves, mannequins and donation boxes. The goods are in a
//! container of their own, which `ledger::cases` changes together with the list on the tile.
use super::cards::{act, card, item, View};
use super::signs::{Sign, Words};
use super::*;
use crate::building;
use crate::dialogs::{Button, ButtonKind, Dialog, DialogBuilder, Input, InputKind, Tone, Values};
use crate::text::{RichText, TextColor, TextRules};
use serde::{Deserialize, Serialize};

/// Gifts of one visitor that wait at the same time.
const EACH: usize = 3;
/// Names on the list of thanks.
const THANKS: usize = 10;
const NOTE: TextRules = TextRules::line(0, 99);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Form {
    /// Shows one item.
    Display,
    /// Shows four.
    Shelf,
    /// Everyone puts something in, and the owner takes it out.
    Gifts,
    /// Wears one thing in each place of the body.
    Mannequin,
}
impl Form {
    pub const fn places(self) -> usize {
        match self {
            Self::Display => 1,
            Self::Shelf => 4,
            Self::Gifts => 20,
            Self::Mannequin => blocks::SLOTS.len(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Thing {
    pub raw: u32,
    pub count: u32,
    pub by: AccountId,
    /// At the time of giving.
    pub name: String,
    pub note: String,
    /// Where a mannequin wears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<u8>,
}
impl Thing {
    fn called(&self) -> String {
        let name = blocks::name(self.raw).unwrap_or("item".into());
        match self.count {
            1 => name.into(),
            n => format!("{n} {name}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Case {
    pub form: Form,
    /// The oldest first.
    pub things: Vec<Thing>,
    /// Who gave something, and what, also after it was taken out.
    pub thanks: Vec<(String, String)>,
    /// On the sign of a mannequin.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

impl Case {
    pub fn new(form: Form) -> Self {
        Self {
            form,
            things: Vec::new(),
            thanks: Vec::new(),
            text: String::new(),
        }
    }
    /// What has to go before something else fits, because a mannequin wears it there.
    pub fn in_the_way(&self, thing: &Thing) -> Option<&Thing> {
        let worn = self.things.iter().find(|t| t.slot == thing.slot);
        worn.filter(|_| self.form == Form::Mannequin)
    }
    /// After somebody put something in. `manages` is true for the owner and co-owners.
    pub fn with(&self, thing: Thing, manages: bool) -> ComfortResult<Self> {
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        NOTE.check(&thing.note)?;
        let gifts = self.form == Form::Gifts;
        if !gifts && !manages {
            return Err(ComfortError::forbidden("only the owner puts items here"));
        }
        if self.form == Form::Mannequin {
            let fits = thing
                .slot
                .is_some_and(|s| usize::from(s) < self.form.places());
            if !fits || thing.count != 1 {
                return refuse("It only wears clothes.");
            }
            if self.in_the_way(&thing).is_some_and(|t| t.raw == thing.raw) {
                return refuse("It wears that already.");
            }
        }
        if self.things.len() >= self.form.places() && self.in_the_way(&thing).is_none() {
            return refuse(match self.form {
                Form::Display => "Remove what's in there first!",
                Form::Shelf | Form::Mannequin => "The shelf is full.",
                Form::Gifts => "You aren't able to fit another gift inside, it's jammed full.",
            });
        }
        let mine = self.things.iter().filter(|t| t.by == thing.by).count();
        if gifts && !manages && mine >= EACH {
            return refuse(
                "Three of your gifts are waiting already. Let the owner open them first.",
            );
        }
        let mut next = self.clone();
        if gifts {
            next.thanks.push((thing.name.clone(), thing.called()));
            let more = next.thanks.len().saturating_sub(THANKS);
            next.thanks.drain(..more);
        }
        let worn = self.in_the_way(&thing).cloned();
        next.things.retain(|t| Some(t) != worn.as_ref());
        next.things.push(thing);
        Ok(next)
    }
    /// What clients draw, by place.
    pub fn shown(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.form.places()).map(|n| {
            let thing = match self.form {
                Form::Mannequin => self
                    .things
                    .iter()
                    .find(|t| t.slot.map(usize::from) == Some(n)),
                _ => self.things.get(n),
            };
            thing.map_or(0, |t| t.raw)
        })
    }
}

/// One of several things that can be chosen with a check.
fn check(i: usize) -> String {
    format!("item_{i}")
}
fn white(text: impl Into<String>) -> RichText {
    RichText::default().colored(text, TextColor::White)
}
/// Takes back what is checked, or everything.
fn takes(new: DialogBuilder, chosen: &str, all: &str) -> DialogBuilder {
    let red = |text: &str| RichText::default().colored(text, TextColor::Red);
    new.spacer()
        .push_button(Button::new("take", red(chosen), ButtonKind::Submit))
        .push_button(Button::new("all", red(all), ButtonKind::Action))
}

fn page(raw: u32, case: &Case, manages: bool) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).unwrap_or("Box".into());
    match case.form {
        Form::Gifts => gifts(card("card.case", &name, raw)?, case, manages),
        Form::Mannequin if manages => {
            let title = format!("Edit {name}");
            dressed(card("card.case", &title, raw)?, case)
        }
        _ => shelf(card("card.case", &name, raw)?, case, manages),
    }
}

fn gifts(new: DialogBuilder, case: &Case, manages: bool) -> ComfortResult<Dialog> {
    let n = case.things.len();
    let count = |before: &str, after: &str| {
        RichText::new(before)
            .colored(n.to_string(), TextColor::White)
            .text(after)
    };
    let new = match (n, manages) {
        (0, _) => new.text("The box is currently empty."),
        (_, true) => {
            let rows = case.things.iter().enumerate();
            let new = new.text(count("You have ", " gift waiting:"));
            let new = new.each(rows, |d, (i, thing)| {
                let name = blocks::name(thing.raw).unwrap_or("item".into());
                let line = RichText::new(format!("{name} ("))
                    .colored(thing.count.to_string(), TextColor::White)
                    .text(") from ")
                    .colored(&thing.name, TextColor::White);
                let line = match thing.note.is_empty() {
                    true => line,
                    false => line.colored(format!("- \"{}\"", thing.note), TextColor::Pink),
                };
                let kind = InputKind::Toggle { value: false };
                d.field(Input::new(&check(i), line, kind))
            });
            takes(new, "Retrieve Selected Gifts", "Retrieve All Gifts")
        }
        // What is in a box is between the giver and the owner.
        (_, false) => new.text(count("You see ", " gift in the box!")),
    };
    let full = n >= case.form.places();
    let new = match full {
        true => new.text(
            RichText::new("This box already has ")
                .append(white(n.to_string()))
                .text(" gifts in it, can't add more until you clear them."),
        ),
        false => new.spacer().text(
            "Want to leave a gift for the owner? Select an item in your backpack and use it on \
             the box.",
        ),
    };
    let row = |(who, what): &(String, String)| format!("{who}: {what}");
    let thanks = case.thanks.iter().rev().map(row);
    new.when(!case.thanks.is_empty(), |d| {
        d.spacer().text(white("Thanks to")).list(thanks)
    })
    .close_button("Cancel")
    .build()
}

/// A mannequin for those who may dress it.
fn dressed(new: DialogBuilder, case: &Case) -> ComfortResult<Dialog> {
    let new = new
        .text(
            "To dress, select a clothing item then use on the mannequin. To remove clothes, \
             punch it or select which item to remove.",
        )
        .text("It will go into your backpack if you have room.");
    let rows = case.things.iter().enumerate();
    let new = new.each(rows, |d, (i, thing)| {
        let kind = InputKind::Toggle { value: false };
        d.field(Input::new(&check(i), thing.called(), kind))
    });
    let new = match case.things.is_empty() {
        true => new,
        false => takes(new, "Remove Selected Items", "Remove All Items"),
    };
    new.push_button(act("swap", "Swap with what I wear", Tone::Plain))
        .spacer()
        .field(
            Input::text(
                "text",
                "What would you like to write on its sign?",
                signs::RULES,
            )
            .with_text(case.text.clone()),
        )
        .push_button(Button::new("write", "OK", ButtonKind::Submit).by_default())
        .close_button("Cancel")
        .build()
}

fn shelf(new: DialogBuilder, case: &Case, manages: bool) -> ComfortResult<Dialog> {
    let mut new = new.text("Items on display here:");
    if case.things.is_empty() {
        new = new.text("None!");
    }
    for (i, thing) in case.things.iter().enumerate() {
        let (icon, line) = (item(thing.raw)?, thing.called());
        let green = RichText::default().colored(&line, TextColor::Green);
        new = match manages {
            true => {
                let key = format!("take.{i}");
                new.push_button(Button::new(&key, line, ButtonKind::Action).icon(icon))
            }
            false => new.entry(icon, green),
        };
    }
    if manages && !case.things.is_empty() {
        new = new
            .text("Press a picture to take that back.")
            .push_button(act("all", "Take All Items", Tone::Plain));
    }
    if manages && case.things.len() < case.form.places() {
        new = new.text("Use an item from your backpack on it to display that item.");
    }
    if !case.text.is_empty() {
        new = new.spacer().text(format!("Its sign says: {}", case.text));
    }
    new.close_button("Okay").build()
}

fn question(raw: u32, held: u32) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).unwrap_or("this".into());
    let ask = RichText::new("How many to put in the box as a gift? (Note: You will ")
        .colored("LOSE", TextColor::Red)
        .text(" the items you give!)");
    let give = RichText::default().colored("Give the item(s)", TextColor::Red);
    card("card.gift", &name, raw)?
        .text(ask)
        .number("count", "Count:", i64::from(held), 1, i64::from(held))
        .field(Input::text("note", "Optional Note:", NOTE))
        .spacer()
        .push_button(Button::new("give", give, ButtonKind::Submit))
        .close_button("Cancel")
        .build()
}

impl Connections {
    pub(super) fn show_case(&mut self, slot: usize, place: Sign, case: Case, manages: bool) {
        let dialog = page(place.raw, &case, manages);
        self.show_card(slot, dialog, View::Case(place, case));
    }

    /// Somebody uses an item on such a block.
    pub(super) async fn use_on_case(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        (place, form): (Sign, Form),
        raw: u32,
    ) -> ComfortResult<()> {
        if form != Form::Gifts {
            let give = (raw, 1, String::new());
            return self.put_in(state, slot, account, place, give).await;
        }
        if self.farm.rarity(raw) == Some(1) {
            return Err(ComfortError::conflict(
                "This box only accepts items of rarity 2 or more.",
            ));
        }
        let held = self.held(state, slot, raw);
        self.show_card(slot, question(raw, held), View::Gift(place, raw));
        Ok(())
    }

    /// The answer to the question for a gift.
    pub(super) async fn answer_gift(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        (place, raw): (Sign, u32),
        values: &Values,
    ) -> ComfortResult<()> {
        let count = u32::try_from(values.number("count").unwrap_or(0)).unwrap_or(0);
        let note = values.text("note").unwrap_or("").trim().to_owned();
        // Everyone in the world hears of a gift, and the owner reads the note.
        self.hub.may_write(account, ledger::now_ms())?;
        self.put_in(state, slot, account, place, (raw, count, note))
            .await
    }

    async fn put_in(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
        (raw, count, note): (u32, u32, String),
    ) -> ComfortResult<()> {
        self.near(state, slot, &place)?;
        // What was offered in a trade must not vanish from the bag meanwhile.
        if self.deal_of(account).is_some() {
            return Err(ComfortError::conflict("Finish your trade first."));
        }
        let thing = Thing {
            raw,
            count,
            by: account,
            name: self.name_of(slot),
            note,
            slot: self.place_on(&place, raw),
        };
        let told = format!("{} puts {} into the", thing.name, thing.called());
        let at = (place.place, place.raw);
        let put = self.ledger.put_later(account, &place.world, at, thing);
        let (cell, ticket, case) = put.await?;
        let name = blocks::name(place.raw).unwrap_or("Box".into());
        let news = (case.form == Form::Gifts).then(|| tools::Change::News {
            world: place.world.clone(),
            text: format!("{told} {name}."),
        });
        self.changed_case(state, account, place, (cell, ticket, case), news)
            .await
    }

    /// A button on the page of such a block. Only what the page showed is taken.
    pub(super) async fn answer_case(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        (place, case): (Sign, Case),
        (action, values): (&str, &Values),
    ) -> ComfortResult<()> {
        if case.form == Form::Mannequin && action == "swap" {
            return self.swap_clothes(state, slot, account, place).await;
        }
        if case.form == Form::Mannequin && action == "write" {
            let text = values.text("text").unwrap_or("").trim().to_owned();
            self.near(state, slot, &place)?;
            self.hub.may_write(account, ledger::now_ms())?;
            let at = (place.place, place.raw);
            let wrote = self.ledger.caption_later(account, &place.world, at, text);
            let changed = wrote.await?;
            return self
                .changed_case(state, account, place, changed, None)
                .await;
        }
        let n = action.strip_prefix("take.").and_then(|n| n.parse().ok());
        let wanted = match n.and_then(|n: usize| case.things.get(n)) {
            Some(thing) => vec![thing.clone()],
            None if action == "all" => case.things,
            None if action == "take" => {
                let chosen = |i: &usize| values.toggle(&check(*i)).unwrap_or(false);
                let all = case.things.iter().enumerate();
                let chosen = all.filter(|(i, _)| chosen(i)).map(|(_, t)| t.clone());
                chosen.collect()
            }
            None => return Ok(()),
        };
        if wanted.is_empty() {
            return Ok(());
        }
        self.near(state, slot, &place)?;
        let at = (place.place, place.raw);
        let took = self.ledger.take_later(account, &place.world, at, &wanted);
        let (cell, ticket, case, taken) = took.await?;
        let what: Vec<_> = taken.iter().map(Thing::called).collect();
        let mut text = format!("You take {}.", what.join(", "));
        if taken.len() < wanted.len() {
            text += " There is no room for the rest, or it is gone.";
        }
        let answer = Some(tools::Change::Answer(text));
        self.changed_case(state, account, place, (cell, ticket, case), answer)
            .await
    }

    /// A punch takes off what a mannequin put on last.
    pub(super) async fn undress_one(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
        case: Case,
    ) -> ComfortResult<()> {
        let last = format!("take.{}", case.things.len().saturating_sub(1));
        let pressed = (last.as_str(), &Values::default());
        self.answer_case(state, slot, account, (place, case), pressed)
            .await
    }

    /// Where a mannequin wears something. Other blocks do not ask.
    fn place_on(&self, place: &Sign, raw: u32) -> Option<u8> {
        let kind = blocks::find(place.raw)?.kind;
        let cloth = blocks::cloth(raw)?;
        (kind == blocks::Kind::Case(Form::Mannequin)).then_some(cloth.slot)
    }

    /// Player and mannequin change clothes, all at once.
    async fn swap_clothes(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
    ) -> ComfortResult<()> {
        self.near(state, slot, &place)?;
        if self.deal_of(account).is_some() {
            return Err(ComfortError::conflict("Finish your trade first."));
        }
        let name = self.name_of(slot);
        let worn = self.worn[slot]
            .iter()
            .zip(0..)
            .filter(|(raw, _)| **raw != 0);
        let give = worn.map(|(raw, place)| Thing {
            raw: (*raw).into(),
            count: 1,
            by: account,
            name: name.clone(),
            note: String::new(),
            slot: Some(place),
        });
        let give: Vec<_> = give.collect();
        let at = (place.place, place.raw);
        let swapped = self.ledger.swap_later(account, &place.world, at, give);
        let (cell, ticket, case, taken) = swapped.await?;
        let mut outfit = crate::inventory::Outfit::default();
        for thing in &taken {
            if let Some(at) = thing.slot.and_then(|s| outfit.get_mut(usize::from(s))) {
                *at = u16::try_from(thing.raw).unwrap_or(0);
            }
        }
        let answer = Some(tools::Change::Answer("You swap clothes.".into()));
        self.changed_case(state, account, place, (cell, ticket, case), answer)
            .await?;
        self.dress(state, slot, account, outfit)
    }

    pub(super) fn near(&self, state: &EngineState, slot: usize, place: &Sign) -> ComfortResult<()> {
        let away = || ComfortError::conflict("You are too far away.");
        let (player, here) = self.here(state, slot).ok_or_else(away)?;
        let body = state.players.get(&player).ok_or_else(away)?.body;
        match here == place.world && building::within_reach(body, place.place.0, place.place.1) {
            true => Ok(()),
            false => Err(away()),
        }
    }

    async fn changed_case(
        &mut self,
        state: &mut EngineState,
        account: AccountId,
        Sign { world, place, raw }: Sign,
        (cell, ticket, case): (TileCell, u64, Case),
        more: Option<tools::Change>,
    ) -> ComfortResult<()> {
        let there = signs::attachment(raw, &Words::Case(case));
        let tile = tools::Change::Tile {
            world,
            place,
            frame: tools::tile_frame(place.0, place.1, cell, Some(&there)),
            experience: 0,
            seen: Vec::new(),
        };
        let all = std::iter::once(tile).chain(more);
        self.unconfirmed
            .extend(all.map(|change| tools::Unconfirmed {
                ticket,
                account,
                change,
            }));
        self.sync(state, account).await.map(drop)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};

    pub fn thing(by: u64, raw: u32, count: u32) -> Thing {
        Thing {
            raw,
            count,
            by: AccountId::new(by).unwrap(),
            name: format!("P{by}"),
            note: String::new(),
            slot: None,
        }
    }

    #[test]
    fn each_form_has_its_places_and_its_givers() {
        for form in [Form::Display, Form::Shelf] {
            let mut case = Case::new(form);
            let stranger = case.with(thing(2, 2, 1), false).unwrap_err();
            assert_eq!(stranger.kind(), ErrorKind::Forbidden);
            for _ in 0..form.places() {
                case = case.with(thing(1, 2, 1), true).unwrap();
            }
            assert!(case.with(thing(1, 2, 1), true).is_err() && case.thanks.is_empty());
        }
        let mut case = Case::new(Form::Gifts);
        for by in 2..8 {
            for _ in 0..EACH {
                case = case.with(thing(by, 2, 1), false).unwrap();
            }
            assert!(case.with(thing(by, 2, 1), false).is_err());
        }
        assert_eq!((case.things.len(), case.thanks.len()), (18, THANKS));
        case = case.with(thing(9, 2, 1), false).unwrap();
        case = case.with(thing(9, 2, 1), false).unwrap();
        assert!(case.with(thing(1, 2, 1), true).is_err());
        let long = Thing {
            note: "x".repeat(100),
            ..thing(3, 2, 1)
        };
        assert!(Case::new(Form::Gifts).with(long, false).is_err());
    }

    #[test]
    fn a_mannequin_wears_one_thing_in_each_place() {
        let on = |raw, slot| Thing {
            slot: Some(slot),
            ..thing(1, raw, 1)
        };
        let bare = Case::new(Form::Mannequin);
        assert!(bare.with(on(48, 2), false).is_err());
        assert!(bare.with(thing(1, 2, 1), true).is_err());
        assert!(bare.with(on(48, 9), true).is_err());
        let two = Thing {
            count: 2,
            ..on(48, 2)
        };
        assert!(bare.with(two, true).is_err());
        let mut case = bare.with(on(48, 2), true).unwrap();
        case = case.with(on(98, 5), true).unwrap();
        assert!(case.with(on(48, 2), true).is_err());
        assert_eq!(case.in_the_way(&on(50, 2)).map(|t| t.raw), Some(48));
        case = case.with(on(50, 2), true).unwrap();
        assert_eq!(case.things.len(), 2);
        assert_eq!(
            case.shown().collect::<Vec<_>>(),
            [0, 0, 50, 0, 0, 98, 0, 0, 0]
        );
        case.text = "Hi".into();
        let (flag, bytes) = signs::attachment(1420, &Words::Case(case.clone()));
        assert_eq!((flag, bytes.len()), (0x0001_0000, 1 + 2 + 2 + 1 + 4 + 18));
        assert_eq!(bytes[..10], [14, 2, 0, b'H', b'i', 0, 255, 255, 255, 255]);
        assert_eq!(bytes[10..], *b"\0\0\0\0\x32\0\0\0\0\0\x62\0\0\0\0\0\0\0");
        let shown = |manages| {
            let dialog = page(1420, &case, manages).unwrap();
            NativeRenderer.render(&dialog, "t").unwrap()
        };
        assert!(shown(true).contains("swap") && shown(true).contains("add_text_input|text|"));
        let other = shown(false);
        assert!(other.contains("Its sign says: Hi") && !other.contains("swap"));
        // One line for each of the two, and no way to take them.
        assert_eq!(other.matches("add_label_with_icon|small|").count(), 2);
        assert!(shown(true).contains("|item_1|") && !other.contains("item_1"));
    }

    #[test]
    fn clients_get_the_items_and_only_the_owner_sees_gifts() {
        let shelf = Case::new(Form::Shelf);
        let shelf = shelf.with(thing(1, 2, 1), true).unwrap();
        let shelf = shelf.with(thing(1, 10, 1), true).unwrap();
        let (flag, bytes) = signs::attachment(3794, &Words::Case(shelf.clone()));
        let want = [43, 2, 0, 0, 0, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!((flag, &bytes[..]), (0x0001_0000, &want[..]));
        let one = Words::Case(Case::new(Form::Display));
        assert_eq!(signs::attachment(2946, &one).1, [23, 0, 0, 0, 0]);
        // Without its container the list means nothing, for example in a copied world.
        let mut detail = Words::Case(shelf.clone()).detail();
        assert_eq!(
            Words::read(&detail),
            Some(Words::Case(Case::new(Form::Shelf)))
        );
        detail.container = crate::base::ContainerId::new(5);
        assert_eq!(Words::read(&detail), Some(Words::Case(shelf)));

        let secret = Thing {
            note: "for you|x".into(),
            ..thing(2, 10, 3)
        };
        let gifts = Case::new(Form::Gifts).with(secret, false).unwrap();
        let shown = |manages| {
            let dialog = page(1452, &gifts, manages).unwrap();
            NativeRenderer.render(&dialog, "t").unwrap()
        };
        let (own, other) = (shown(true), shown(false));
        let line = "Rock (`w3``) from `wP2```p- \"for you/x\"``";
        assert!(own.contains(line) && own.contains("|item_0|"), "{own}");
        assert!(
            !other.contains("for you") && !other.contains("item_0"),
            "{other}"
        );
        assert!(other.contains("P2: 3 Rock"), "{other}");
        let there = |c| signs::attachment(1452, &Words::Case(c)).0;
        assert_eq!(there(gifts), 0x0041_0000);
        assert_eq!(there(Case::new(Form::Gifts)), 0x0001_0000);
    }
}
