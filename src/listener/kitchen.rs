//! Ovens, what is cooked in them, and what a meal does. An oven is a tile with the times at which
//! everything went in, so it needs no timer. The clock of the server decides how good a dish is.
use super::cards::{act, card, item, View};
use super::signs::{Sign, Words};
use super::*;
use crate::dialogs::{Button, ButtonKind, Dialog, Tone, Values};
use crate::text::format::duration;
use serde::{Deserialize, Serialize};

/// Ovens and their price. The second one forgives more.
pub(super) const OVENS: [(u16, u16); 2] = [(4618, 150), (4620, 800)];
const MASTER: u32 = 4620;

const SALT: u16 = 4568;
const PEPPER: u16 = 4570;
const SUGAR: u16 = 4572;
const SPICES: [u16; 3] = [SALT, PEPPER, SUGAR];
const FLOUR: u16 = 4562;
const WATER: u16 = 822;
const DOUGH: u16 = 956;
const MILK: u16 = 868;
const EGG: u16 = 874;
const CHOCOLATE: u16 = 4610;
const SPRINKLES: u16 = 5376;
const HONEY: u16 = 3836;
const BACON: u16 = 4586;
const TOMATO: u16 = 962;
const ONION: u16 = 4602;
const CHERRY: u16 = 4766;
const LEMON: u16 = 4666;
const BLUEBERRY: u16 = 196;
const APPLE: u16 = 676;
const COCONUT: u16 = 7054;
const MARSHMALLOW: u16 = 4624;
const PINEAPPLE: u16 = 4764;
const RICE: u16 = 3472;
const LETTUCE: u16 = 4564;
const CORN: u16 = 4670;
const SALSA: u16 = 4560;
const CHEESE: u16 = 664;
const ICE: u16 = 6314;
const NUTMEG: u16 = 7462;
const GINGERBREAD: u16 = 5416;
const JUICE: u16 = 4984;
const CHICKEN: u16 = 4588;
const BEEF: u16 = 4580;
const FISH: u16 = 3468;
const AVOCADO: u16 = 4672;
const SWEET_POTATO: u16 = 10272;
const PUMPKIN: u16 = 1198;

/// What the store sells for cooking, and for how many gems a pack of [`PORTION`].
#[rustfmt::skip]
pub(super) const PANTRY: [(u16, u16); 23] = [
    (FLOUR, 5), (SALT, 3), (PEPPER, 3), (SUGAR, 3), (HONEY, 6), (BACON, 8), (CHOCOLATE, 6),
    (MARSHMALLOW, 5), (SPRINKLES, 5), (COCONUT, 6), (ICE, 3), (NUTMEG, 5), (PINEAPPLE, 7),
    (JUICE, 6), (LETTUCE, 5), (CORN, 5), (SALSA, 6), (CHICKEN, 10), (BEEF, 10), (FISH, 10),
    (AVOCADO, 7), (GINGERBREAD, 7), (SWEET_POTATO, 6),
];
pub(super) const PORTION: u8 = 5;
/// Fruit that only grows on trees, like blocks. The mud glob is a parent of the tomato.
pub(super) const CROPS: [u16; 8] = [BLUEBERRY, 368, APPLE, WATER, TOMATO, ONION, LEMON, CHERRY];

/// Times are tenths of a second at low heat.
#[derive(Debug, PartialEq)]
pub(super) struct Recipe {
    /// The least score for each, the best first.
    dishes: &'static [(u8, u16)],
    /// From the first ingredient to the perfect punch.
    perfect: u32,
    timed: &'static [(u16, u32)],
    anytime: &'static [u16],
    /// The least and the most of salt, pepper and sugar, and what one more or less costs.
    spices: [(u8, u8, u8); 3],
}
const NO: (u8, u8, u8) = (0, 0, 10);
const fn some(n: u8) -> (u8, u8, u8) {
    (n, n, 5)
}

#[rustfmt::skip]
const RECIPES: [Recipe; 17] = [
    Recipe { dishes: &[(60, 4594)], perfect: 830, timed: &[(APPLE, 0), (DOUGH, 233), (EGG, 233)], anytime: &[HONEY], spices: [some(1), NO, some(2)] },
    Recipe { dishes: &[(60, 4604)], perfect: 1000, timed: &[(RICE, 0), (ONION, 337), (CHICKEN, 337), (TOMATO, 700)], anytime: &[], spices: [some(1), some(2), NO] },
    Recipe { dishes: &[(60, 4598)], perfect: 660, timed: &[(BEEF, 0), (DOUGH, 63), (BACON, 163), (TOMATO, 363), (LETTUCE, 650)], anytime: &[], spices: [(0, 1, 5); 3] },
    Recipe { dishes: &[(60, 4596)], perfect: 600, timed: &[(FLOUR, 0), (EGG, 0), (MILK, 267), (BLUEBERRY, 400)], anytime: &[], spices: [NO, NO, some(2)] },
    Recipe { dishes: &[(100, 13440), (60, 4674)], perfect: 660, timed: &[(SALSA, 0), (WATER, 0), (CORN, 0), (LEMON, 650), (AVOCADO, 650)], anytime: &[], spices: [some(2), NO, NO] },
    Recipe { dishes: &[(60, 5984)], perfect: 600, timed: &[(EGG, 0), (CHOCOLATE, 100), (SPRINKLES, 440), (MARSHMALLOW, 500)], anytime: &[], spices: [NO, NO, some(2)] },
    Recipe { dishes: &[(60, 7056)], perfect: 1000, timed: &[(FLOUR, 0), (RICE, 0), (COCONUT, 270), (CHOCOLATE, 500), (CHERRY, 900)], anytime: &[], spices: [NO, NO, NO] },
    Recipe { dishes: &[(60, 6316)], perfect: 830, timed: &[(PINEAPPLE, 0), (JUICE, 430), (MILK, 500), (BLUEBERRY, 630), (ICE, 820)], anytime: &[], spices: [NO, NO, some(2)] },
    Recipe { dishes: &[(60, 7466)], perfect: 730, timed: &[(COCONUT, 0), (EGG, 130), (MILK, 400), (NUTMEG, 720), (ICE, 720)], anytime: &[], spices: [NO, NO, some(2)] },
    Recipe { dishes: &[(60, 1474)], perfect: 600, timed: &[(DOUGH, 0), (EGG, 0), (BACON, 100), (MILK, 260)], anytime: &[], spices: [some(1), NO, NO] },
    Recipe { dishes: &[(95, 5414), (60, 5452)], perfect: 800, timed: &[(GINGERBREAD, 0), (EGG, 200), (CHOCOLATE, 300), (SPRINKLES, 630)], anytime: &[HONEY], spices: [NO, NO, some(2)] },
    Recipe { dishes: &[(60, 4592)], perfect: 600, timed: &[(SALSA, 0), (DOUGH, 0), (FISH, 265), (CHEESE, 490), (LETTUCE, 570)], anytime: &[], spices: [some(1), some(1), NO] },
    Recipe { dishes: &[(60, 3240)], perfect: 500, timed: &[(WATER, 0), (CHOCOLATE, 0), (MILK, 160), (MARSHMALLOW, 400)], anytime: &[HONEY], spices: [NO, NO, some(3)] },
    Recipe { dishes: &[(60, 10270)], perfect: 663, timed: &[(FLOUR, 0), (ONION, 0), (EGG, 63), (SWEET_POTATO, 63), (BACON, 163)], anytime: &[], spices: [some(1), some(2), NO] },
    Recipe { dishes: &[(60, 10988)], perfect: 815, timed: &[(PINEAPPLE, 0), (DOUGH, 220), (BACON, 320), (TOMATO, 510), (CHEESE, 710)], anytime: &[], spices: [NO, NO, NO] },
    Recipe { dishes: &[(60, 7464)], perfect: 810, timed: &[(GINGERBREAD, 0), (EGG, 200), (MILK, 460), (PUMPKIN, 540), (NUTMEG, 800)], anytime: &[], spices: [some(1), NO, some(1)] },
    // Dough that is taken out again, for whoever has flour left.
    Recipe { dishes: &[(60, DOUGH)], perfect: 100, timed: &[(DOUGH, 0)], anytime: &[], spices: [NO, NO, NO] },
];

/// Milliseconds in which flour and water become dough.
const KNEAD: u64 = 10_000;
/// Ingredients in one oven, and spoons of one spice.
const MOST: usize = 12;
const SPOONS: u8 = 10;
const HEATS: [&str; 3] = ["Low", "Medium", "High"];

impl Recipe {
    fn ingredients(&self) -> impl Iterator<Item = u16> + '_ {
        let timed = self.timed.iter().map(|t| t.0);
        timed.chain(self.anytime.iter().copied())
    }
    /// Whether all of it can be had, by the item file.
    fn known(&self) -> bool {
        let spices = self.spices.iter().zip(SPICES).filter(|(s, _)| s.0 > 0);
        self.ingredients()
            .chain(self.dishes.iter().map(|d| d.1))
            .chain(spices.map(|(_, raw)| raw))
            .all(|raw| blocks::exists(raw.into()))
    }
    /// The ingredients that are missing, or None if something is in there that does not belong.
    fn missing(&self, food: &[(u16, u64)]) -> Option<Vec<u16>> {
        let mut left: Vec<_> = self.ingredients().collect();
        for (raw, _) in food {
            left.remove(left.iter().position(|l| l == raw)?);
        }
        Some(left)
    }
    /// From 0 to 100, if exactly these ingredients are in the oven.
    fn score(&self, oven: &Oven, now: u64) -> Option<u8> {
        if !self.missing(&oven.food)?.is_empty() {
            return None;
        }
        let mut timed: Vec<_> = self.timed.to_vec();
        timed.sort_unstable();
        let mut inside = oven.food.clone();
        inside.sort_unstable();
        let mut points = Vec::new();
        for (raw, at) in &timed {
            // The first of a kind that went in is the first that the recipe wants.
            let place = inside.iter().position(|f| f.0 == *raw)?;
            let cooked = now.saturating_sub(inside.remove(place).1) as f64 / 1000.;
            let ideal = f64::from(self.perfect - at) / 10.;
            let off = (cooked * f64::from(oven.heat) - ideal).abs();
            points.push((100. - (off - 3.).max(0.) * 4.).max(0.));
        }
        let mut score = points.iter().sum::<f64>() / points.len().max(1) as f64;
        for ((least, most, costs), has) in self.spices.iter().zip(oven.spices) {
            let off = least.saturating_sub(has).max(has.saturating_sub(*most));
            score -= f64::from(off) * f64::from(*costs);
        }
        Some(score.round().clamp(0., 100.) as u8)
    }
}

fn recipes() -> impl Iterator<Item = &'static Recipe> {
    RECIPES.iter().filter(|r| r.known())
}
/// Everything here that players only hold. What is a block is known as one.
pub(super) fn goods() -> impl Iterator<Item = u16> {
    let pantry = PANTRY.iter().map(|p| p.0);
    let dishes = RECIPES
        .iter()
        .flat_map(|r| r.dishes)
        .map(|d| d.1)
        .filter(|raw| *raw != 5414 && *raw != 13440);
    pantry.chain(dishes).chain([DOUGH, 5414, 13440])
}
pub(super) fn cookable(raw: u32) -> bool {
    let is = |r: u16| u32::from(r) == raw;
    SPICES.into_iter().any(is) || recipes().any(|r| r.ingredients().any(is))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Oven {
    /// What went in, and when.
    pub food: Vec<(u16, u64)>,
    /// Salt, pepper and sugar.
    pub spices: [u8; 3],
    /// 1 to 3, by which time runs faster.
    pub heat: u8,
}

/// What somebody does with an oven. It is applied to what is there by then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Act {
    /// An item, and the heat if it is the first one.
    Add(u16, Option<u8>),
    Serve,
}

/// What comes out of an oven.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Served {
    Dish(u16, u8),
    Ruined(u8),
    Nothing,
}

impl Oven {
    pub fn with(&self, raw: u16, heat: Option<u8>, now: u64) -> ComfortResult<Self> {
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        let mut next = self.clone();
        if let Some(n) = SPICES.iter().position(|s| *s == raw) {
            if self.food.is_empty() {
                return refuse("You can't start a meal with a spice.");
            }
            if self.spices[n] >= SPOONS {
                return refuse("That's way too much spice!");
            }
            next.spices[n] += 1;
            return Ok(next);
        }
        if !cookable(raw.into()) {
            return refuse("Nobody cooks with that.");
        }
        if self.food.is_empty() {
            let heat = heat.filter(|h| (1..=3).contains(h));
            next = Self {
                heat: heat.ok_or_else(|| ComfortError::conflict("Choose the heat first."))?,
                ..Self::default()
            };
        }
        if self.food.len() >= MOST {
            return refuse("The oven is full!");
        }
        next.food.push((raw, now));
        let fresh = |what| {
            let is = |f: &(u16, u64)| f.0 == what && now.saturating_sub(f.1) <= KNEAD;
            next.food.iter().position(is)
        };
        if let (Some(a), Some(b)) = (fresh(FLOUR), fresh(WATER)) {
            next.food.remove(a.max(b));
            next.food.remove(a.min(b));
            next.food.push((DOUGH, now));
        }
        Ok(next)
    }
    /// What a punch takes out.
    pub fn served(&self, raw: u32, now: u64) -> Served {
        let least = if raw == MASTER { 50 } else { 60 };
        let mut best = Served::Nothing;
        for recipe in recipes() {
            let Some(score) = recipe.score(self, now) else {
                continue;
            };
            let good = |d: &&(u8, u16)| score >= if d.0 == 60 { least } else { d.0 };
            match recipe.dishes.iter().find(good) {
                Some((_, dish)) => return Served::Dish(*dish, score),
                None => best = Served::Ruined(score),
            }
        }
        best
    }
    fn began(&self) -> u64 {
        self.food.iter().map(|f| f.1).min().unwrap_or(0)
    }
}

/// What a meal makes better.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Boost {
    Growth,
    Gems,
    Harvest,
    Experience,
}
const BOOSTS: [Boost; 4] = [
    Boost::Growth,
    Boost::Gems,
    Boost::Harvest,
    Boost::Experience,
];
impl Boost {
    const fn text(self) -> &'static str {
        match self {
            Self::Growth => "trees you plant grow 10% faster",
            Self::Gems => "every tenth block you lose leaves another gem",
            Self::Harvest => "every fourth tree gives one more",
            Self::Experience => "half as much experience again",
        }
    }
}
const MINUTE: u64 = 60_000;
/// Meals, what they do, and for how many minutes.
#[rustfmt::skip]
const MEALS: [(u16, Boost, u64); 27] = [
    (950, Boost::Growth, 10), (958, Boost::Experience, 10), (964, Boost::Harvest, 10),
    (966, Boost::Gems, 10), (968, Boost::Experience, 15), (1474, Boost::Growth, 30),
    (1634, Boost::Experience, 5), (3240, Boost::Experience, 30), (3474, Boost::Harvest, 10),
    (3600, Boost::Gems, 10), (3816, Boost::Growth, 10), (4410, Boost::Growth, 5),
    (4592, Boost::Gems, 30), (4594, Boost::Growth, 30), (4596, Boost::Experience, 30),
    (4598, Boost::Experience, 30), (4604, Boost::Gems, 30), (4674, Boost::Gems, 30),
    (5114, Boost::Growth, 5), (5452, Boost::Harvest, 30), (5984, Boost::Harvest, 30),
    (6316, Boost::Growth, 30), (7056, Boost::Experience, 30), (7464, Boost::Harvest, 30),
    (7466, Boost::Harvest, 30), (10270, Boost::Gems, 30), (10988, Boost::Harvest, 30),
];
fn meal(raw: u32) -> Option<(Boost, u64)> {
    let found = MEALS.iter().find(|m| u32::from(m.0) == raw)?;
    Some((found.1, found.2))
}
pub(super) fn edible(raw: u32) -> bool {
    meal(raw).is_some()
}

/// Until when each boost of a player lasts. Forgotten when the server stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Meals([u64; 4]);
impl Meals {
    pub fn has(&self, boost: Boost, now: u64) -> bool {
        self.0[boost as usize] > now
    }
    /// The same again starts its time anew. Different ones add up.
    fn eat(&mut self, raw: u32, now: u64) -> Option<String> {
        let (boost, minutes) = meal(raw)?;
        let until = &mut self.0[boost as usize];
        *until = (*until).max(now + minutes * MINUTE);
        Some(format!("{} for {minutes} minutes", boost.text()))
    }
    pub fn over(&self, now: u64) -> bool {
        self.0.iter().all(|until| *until <= now)
    }
    /// A line for each that still lasts.
    pub fn lines(&self, now: u64) -> Vec<String> {
        let lasting = BOOSTS.into_iter().filter(|b| self.has(*b, now));
        lasting
            .map(|b| {
                let left = duration(self.0[b as usize] - now);
                format!("Fed: {}, {left} left", b.text())
            })
            .collect()
    }
}

/// Minutes and seconds.
fn clock(tenths: u32) -> String {
    let seconds = tenths.div_ceil(10);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
fn named(raw: u16) -> String {
    blocks::name(raw.into())
        .unwrap_or("something".into())
        .into()
}
fn spoons(spices: [u8; 3]) -> String {
    let some = spices.iter().zip(SPICES).filter(|(n, _)| **n > 0);
    let some: Vec<_> = some.map(|(n, raw)| format!("{n} {}", named(raw))).collect();
    some.join(", ")
}

fn page(raw: u32, oven: &Oven, now: u64) -> ComfortResult<Dialog> {
    let name = blocks::name(raw).unwrap_or("Oven".into());
    let mut new = card("card.oven", &name, raw)?;
    if oven.food.is_empty() {
        new = new
            .text("Use an ingredient on it to start, and add the others in time.")
            .text("Then punch it at the right moment. The clock of the server counts.");
    } else {
        let heat = usize::from(oven.heat.clamp(1, 3));
        let since = (now.saturating_sub(oven.began()) / 100) as u32;
        new = new.text(format!(
            "{} heat, cooking for {}.",
            HEATS[heat - 1],
            clock(since)
        ));
        for (raw, _) in &oven.food {
            new = new.entry(item((*raw).into())?, named(*raw));
        }
        if oven.spices != [0; 3] {
            new = new.text(format!("Spices: {}", spoons(oven.spices)));
        }
        let fitting = recipes().filter_map(|r| Some((r, r.missing(&oven.food)?)));
        let mut any = false;
        for (recipe, missing) in fitting.take(4) {
            any = true;
            let next = recipe.timed.iter().filter(|t| missing.contains(&t.0));
            let next = next.min_by_key(|t| t.1);
            let when = |tenths: u32| clock(tenths / heat as u32);
            let dish = named(recipe.dishes[recipe.dishes.len() - 1].1);
            new = new.text(match (next, missing.first()) {
                (Some((raw, at)), _) => format!("{dish}: {} at {}", named(*raw), when(*at)),
                (None, Some(raw)) => format!("{dish}: {} at any time", named(*raw)),
                (None, None) => format!("{dish}: punch it at {}", when(recipe.perfect)),
            });
        }
        if !any {
            new = new.text("Nobody knows a dish with all of this.");
        }
    }
    new = new.spacer().header("Cookbook");
    for (n, recipe) in RECIPES.iter().enumerate().filter(|(_, r)| r.known()) {
        let dish = recipe.dishes[recipe.dishes.len() - 1].1;
        let button = Button::new(&format!("recipe.{n}"), named(dish), ButtonKind::Action);
        new = new.push_button(button.icon(item(dish.into())?));
    }
    new.close_button("Close").build()
}

fn recipe_page(recipe: &Recipe) -> ComfortResult<Dialog> {
    let dish = recipe.dishes[recipe.dishes.len() - 1].1;
    let mut new = card("card.recipe", &named(dish), dish.into())?;
    if let Some((boost, minutes)) = meal(dish.into()) {
        new = new.text(format!("{} for {minutes} minutes.", boost.text()));
    }
    new = new.text("Times at low, medium and high heat:");
    let when = |tenths: u32| [1, 2, 3].map(|h| clock(tenths / h)).join(" / ");
    for (raw, at) in recipe.timed {
        let line = format!("{} at {}", named(*raw), when(*at));
        new = new.entry(item((*raw).into())?, line);
    }
    for raw in recipe.anytime {
        new = new.entry(item((*raw).into())?, format!("{} at any time", named(*raw)));
    }
    let spices = recipe.spices.map(|s| s.0);
    if spices != [0; 3] {
        new = new.text(format!("Spices, at any time: {}", spoons(spices)));
    }
    new = new.text(format!("Punch the oven at {}.", when(recipe.perfect)));
    if recipe.timed.iter().any(|t| t.0 == DOUGH) {
        new = new.text("Flour and a water bucket become dough within ten seconds.");
    }
    for (least, better) in &recipe.dishes[..recipe.dishes.len() - 1] {
        new = new.text(format!(
            "With {least} points it becomes a {}.",
            named(*better)
        ));
    }
    new.push_button(act("back", "Back", Tone::Plain))
        .close_button("Close")
        .build()
}

fn heats(raw: u16) -> ComfortResult<Dialog> {
    let mut new = card("card.heat", &format!("Cook {}", named(raw)), raw.into())?
        .text("How hot? More heat is faster, but harder to time.");
    for (n, name) in HEATS.iter().enumerate() {
        let label = format!("{name} heat");
        new = new.push_button(act(&format!("heat.{}", n + 1), &label, Tone::Primary));
    }
    new.close_button("Cancel").build()
}

impl Connections {
    pub(super) fn show_oven(&mut self, slot: usize, place: Sign, oven: &Oven) {
        let dialog = page(place.raw, oven, ledger::now_ms());
        self.show_card(slot, dialog, View::Oven(place));
    }

    pub(super) async fn answer_oven(
        &mut self,
        slot: usize,
        place: Sign,
        (action, _): (&str, &Values),
    ) -> ComfortResult<()> {
        let recipe = action.strip_prefix("recipe.").and_then(|n| n.parse().ok());
        if let Some(recipe) = recipe.and_then(|n: usize| RECIPES.get(n)) {
            self.show_card(slot, recipe_page(recipe), View::Oven(place));
        } else if action == "back" {
            let words = self.ledger.words(&place.world, place.place).await;
            if let Some(Words::Oven(oven)) = words {
                self.show_oven(slot, place, &oven);
            }
        }
        Ok(())
    }

    /// Something goes into an oven, or a punch takes out what is in there.
    pub(super) async fn cook(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
        act: Act,
    ) -> ComfortResult<()> {
        self.near(state, slot, &place)?;
        if self.deal_of(account).is_some() {
            return Err(ComfortError::conflict("Finish your trade first."));
        }
        if let Act::Add(raw, None) = act {
            let words = self.ledger.words(&place.world, place.place).await;
            let empty = matches!(words, Some(Words::Oven(o)) if o.food.is_empty());
            if empty && !SPICES.contains(&raw) {
                self.show_card(slot, heats(raw), View::Heat(place, raw));
                return Ok(());
            }
        }
        let at = (place.place, place.raw);
        let now = ledger::now_ms();
        let cooked = self.ledger.cook_later(account, &place.world, at, act, now);
        let (cell, ticket, served) = cooked.await?;
        self.sync(state, account).await?;
        let (text, experience) = match (act, served) {
            (Act::Add(raw, _), _) => (format!("You toss {} into the oven!", named(raw)), 0),
            (_, Served::Dish(dish, score)) => {
                let text = format!("You cooked {} with a score of {score}!", named(dish));
                // Dough is no meal.
                (
                    text,
                    if dish == DOUGH {
                        0
                    } else {
                        u64::from(score) / 5
                    },
                )
            }
            (_, Served::Ruined(score)) => (format!("The food is ruined, {score} points."), 0),
            (_, Served::Nothing) => ("That doesn't make any dish.".into(), 0),
        };
        let (x, y) = place.place;
        let there = signs::attachment(place.raw, &Words::Oven(Oven::default()));
        let tile = tools::Change::Tile {
            world: place.world,
            place: place.place,
            frame: tools::tile_frame(x, y, cell, Some(&there)),
            experience,
            seen: Vec::new(),
        };
        for change in [tile, tools::Change::Answer(text)] {
            self.unconfirmed.push(tools::Unconfirmed {
                ticket,
                account,
                change,
            });
        }
        Ok(())
    }

    /// Eats one of something.
    pub(super) async fn eat(
        &mut self,
        state: &mut EngineState,
        account: AccountId,
        raw: u32,
    ) -> ComfortResult<()> {
        if self.deal_of(account).is_some() {
            return Err(ComfortError::conflict("Finish your trade first."));
        }
        let ticket = self.ledger.trash_later(account, (raw, 1)).await?;
        self.sync(state, account).await?;
        let now = ledger::now_ms();
        self.hub.meals.retain(|_, m| !m.over(now));
        let does = self.hub.meals.entry(account).or_default().eat(raw, now);
        let name = blocks::name(raw).unwrap_or("something".into());
        let text = format!("You enjoy {name}: {}.", does.unwrap_or_default());
        self.unconfirmed.push(tools::Unconfirmed {
            ticket,
            account,
            change: tools::Change::Bag(text),
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oven(food: &[(u16, u64)], spices: [u8; 3], heat: u8) -> Oven {
        Oven {
            food: food.to_vec(),
            spices,
            heat,
        }
    }

    #[test]
    fn recipes_can_be_followed_and_tell_each_other_apart() {
        for (n, r) in RECIPES.iter().enumerate() {
            let mut food: Vec<_> = r
                .timed
                .iter()
                .map(|t| (t.0, u64::from(t.1) * 100))
                .collect();
            food.extend(r.anytime.iter().map(|raw| (*raw, 0)));
            assert!(food.len() <= MOST && r.timed.iter().all(|t| t.1 < r.perfect));
            let ready = u64::from(r.perfect) * 100;
            let good = oven(&food, r.spices.map(|s| s.0), 1);
            assert_eq!(r.score(&good, ready), Some(100), "{n}");
            let others = RECIPES.iter().filter(|o| o.score(&good, ready).is_some());
            assert_eq!(others.count(), 1, "{n}");
            assert!(r.dishes.windows(2).all(|w| w[0].0 > w[1].0));
            // Every dish but the toys, the man and the dough is a meal.
            for (_, dish) in r.dishes {
                assert!(edible((*dish).into()) || [13440, 5414, DOUGH].contains(dish));
            }
            // One ingredient more or less is another meal.
            let mut less = good.clone();
            less.food.pop();
            assert_eq!(r.score(&less, ready), None);
        }
        assert!(MEALS.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn time_heat_and_spices_decide() {
        let pie = &RECIPES[3];
        let food = [(FLOUR, 0), (EGG, 0), (MILK, 26_700), (BLUEBERRY, 40_000)];
        let score = |o: &Oven, now| pie.score(o, now).unwrap();
        let good = oven(&food, [0, 0, 2], 1);
        // Three seconds do no harm, and each one after that costs four points.
        let at = |s: u64| score(&good, s * 1000);
        assert_eq!(
            [at(57), at(60), at(63), at(65), at(80)],
            [100, 100, 100, 92, 32]
        );
        assert_eq!(score(&oven(&food, [1, 0, 0], 1), 60_000), 80);
        // Three times as hot is three times as fast.
        let fast = food.map(|(raw, at)| (raw, at / 3));
        assert_eq!(score(&oven(&fast, [0, 0, 2], 3), 20_000), 100);
        assert!(score(&oven(&fast, [0, 0, 2], 3), 60_000) < 10);
    }

    #[test]
    fn a_world_keeps_what_is_in_an_oven_and_clients_get_their_bytes() {
        let words = Words::Oven(oven(&[(FLOUR, 5), (EGG, 9)], [1, 0, 2], 3));
        assert_eq!(Words::read(&words.detail()), Some(words.clone()));
        let (flag, bytes) = signs::attachment(4618, &words);
        assert_eq!((flag, bytes.len(), bytes[0]), (0x0001_0000, 21, 55));
        // Nothing starts with a spice, or without heat, or with something that nobody cooks.
        let empty = Oven::default();
        assert!(empty.with(SALT, Some(1), 0).is_err());
        assert!(empty.with(2, Some(1), 0).is_err());
        assert_eq!(empty.served(4618, 0), Served::Nothing);
    }

    #[test]
    fn meals_last_and_add_up() {
        let mut meals = Meals::default();
        assert!(meals.eat(2, 0).is_none() && meals.over(0));
        assert!(meals.eat(4594, 0).unwrap().contains("30 minutes"));
        assert!(meals.has(Boost::Growth, 30 * MINUTE - 1) && !meals.has(Boost::Gems, 0));
        // Tea is shorter than what still lasts.
        meals.eat(5114, MINUTE);
        meals.eat(4604, MINUTE);
        assert_eq!(meals.lines(MINUTE).len(), 2);
        assert_eq!(meals.lines(30 * MINUTE).len(), 1);
        assert!(meals.over(31 * MINUTE));
    }
}
