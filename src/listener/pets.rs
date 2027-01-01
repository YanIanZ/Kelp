//! Battle pets: cages in which they are made, the leash that holds two of them, trainers, gyms,
//! a tournament and duels. A pet consists of the items that made it, see `ledger::pets`. Fights
//! are only in memory, and `battle` has their rules.
use super::cards::{act, card, item, View};
use super::menus::{Place, Sheet, Step};
use super::records::Follow;
use super::signs::{self, Sign, Words};
use super::*;
use crate::dialogs::{Button, ButtonKind, Dialog, DialogBuilder, Input, NoticeKind, Tone, Values};
use crate::inventory::Kennel;
use crate::logon;
use crate::text::{format::duration, RichText, TextColor, TextRules};
use battle::{Battle, End, Pet, Team};
use ledger::pets::Leash;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod battle;
mod powers;
pub(super) use battle::Move;
pub(super) use powers::{breeds, power};

pub(super) const CAGE: u16 = 3548;
pub(super) const CAGE_PRICE: u16 = 200;
pub(super) const LEASH: u16 = 3552;
pub(super) const LEASH_PRICE: u16 = 300;
pub(super) const TRAINER: u16 = 3554;
pub(super) const CRISPR: u16 = 3668;
pub(super) const RESEQUENCER: u16 = 3670;
pub(super) const MEDAL: u16 = 3672;
/// Calls a trainer. The store sells them one by one.
pub(super) const WHISTLE: (u16, u16) = (3676, 100);
/// Gems for the second and the third power of a pet.
pub(super) const SPLICE: u64 = 100;

/// What a trainer has for medals: an item, how many, and the medals.
#[rustfmt::skip]
const SHELF: [(u16, u16, u16); 14] = [
    (3674, 5, 1), (8276, 10, 2), (8278, 5, 2), (8280, 5, 2), (3626, 1, 5), (RESEQUENCER, 1, 10),
    (CRISPR, 1, 20), (3678, 1, 50), (4998, 1, 75), (8894, 1, 80), (3680, 1, 100), (3800, 1, 100),
    (13702, 1, 150), (12304, 1, 200),
];
const DAY: u64 = 86_400_000;
/// Milliseconds for a choice, against a player and against the server.
const TURN: u64 = 30_000;
const PATIENCE: u64 = 300_000;
/// Choices in a row that somebody may miss.
const MISSES: u8 = 3;
const INVITED: u64 = 60_000;
/// Lines about the last rounds on a page.
const LINES: usize = 10;

/// Worn, placed or held, and never in the store.
pub(super) fn made() -> impl Iterator<Item = u16> {
    let shelf = SHELF.iter().map(|s| s.0);
    shelf
        .filter(|raw| ![CRISPR, RESEQUENCER].contains(raw))
        .chain([MEDAL])
}
pub(super) fn goods() -> impl Iterator<Item = u16> {
    [CRISPR, RESEQUENCER, WHISTLE.0].into_iter()
}
/// What goes into a cage.
pub(super) fn is_for_cage(raw: u32) -> bool {
    let raw = u16::try_from(raw).unwrap_or(0);
    raw == RESEQUENCER || power(raw).is_some()
}

const NAMES: [&str; 24] = [
    "Biscuit", "Nugget", "Zigzag", "Tofu", "Pepper", "Moss", "Comet", "Pickle", "Waffle", "Dusty",
    "Mango", "Bolt", "Truffle", "Sprout", "Ziggy", "Cricket", "Maple", "Rocket", "Olive", "Turnip",
    "Bandit", "Pixel", "Clover", "Gizmo",
];
pub(super) fn some_name(raw: u16) -> &'static str {
    NAMES[usize::from(raw / 2) % NAMES.len()]
}
const NAME: TextRules = TextRules::line(1, 16);

/// A cage with what is in it. Its items are in the container that the tile names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Cage {
    pub name: String,
    /// Items, the first of which is what the pet looks like.
    pub powers: Vec<u16>,
    /// Life that it has lost.
    #[serde(default)]
    pub hurt: i32,
}

/// What somebody does with a cage. It is applied to what is there by then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Put(u16),
    /// Makes the second power the first one.
    Turn,
    Name(String),
    Leash,
    /// The pet at a place of the leash, its name and the life that it has lost.
    Bring(usize, String, i32),
    Free,
}

impl Cage {
    pub fn named(&self, name: &str) -> ComfortResult<Self> {
        let name = name.trim();
        let fine = |c: char| c.is_ascii_alphanumeric() || c == ' ';
        if name.is_empty() || !name.chars().all(fine) {
            let text = "Names have only letters, digits and spaces.";
            return Err(ComfortError::conflict(text));
        }
        if self.powers.is_empty() {
            return Err(ComfortError::conflict("There is no pet in this cage."));
        }
        Ok(Self {
            name: name.chars().take(NAME.max.into()).collect(),
            ..self.clone()
        })
    }
    /// Clients draw the first item, and read all three.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = vec![36];
        out.extend((self.name.len() as u16).to_le_bytes());
        out.extend(self.name.as_bytes());
        for n in 0..3 {
            let raw = self.powers.get(n).copied().unwrap_or(0);
            out.extend(u32::from(raw).to_le_bytes());
        }
        out
    }
}

/// Two pets of a trainer: a name, and the items.
type Pair = [(&'static str, [u16; 3]); 2];
#[rustfmt::skip]
const TEAMS: [Pair; 6] = [
    [("Rumble", [1742, 878, 3216]), ("Whistle", [876, 1540, 2762])],
    [("Ember", [900, 2224, 4664]), ("Bubbles", [1394, 1378, 3166])],
    [("Pebble", [2032, 3642, 1014]), ("Zephyr", [1232, 882, 1948])],
    [("Sparky", [1576, 4664, 3686]), ("Puddle", [2212, 4760, 5570])],
    [("Bramble", [1742, 3216, 2986]), ("Frost", [1394, 2212, 3166])],
    [("Drift", [2762, 4938, 1150]), ("Cinder", [900, 1892, 1998])],
];

/// Somebody who waits for a fight.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Trainer {
    team: usize,
    /// Goes home then.
    until: u64,
}
impl Trainer {
    pub fn new(now: u64) -> Self {
        Self {
            team: (now / 7 % TEAMS.len() as u64) as usize,
            until: now + DAY,
        }
    }
    fn pair(&self) -> &'static Pair {
        &TEAMS[self.team % TEAMS.len()]
    }
    /// A name, the pets as a list, and a number that nobody has explained.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = vec![37];
        let name = "Pet Trainer";
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(name.as_bytes());
        out.extend(2u32.to_le_bytes());
        for (_, items) in self.pair() {
            out.extend(u32::from(items[0]).to_le_bytes());
        }
        out.extend(0u32.to_le_bytes());
        out
    }
}

/// The name of a gym, who leads it, the picture of its badge, and the pets.
struct Gym {
    name: &'static str,
    leader: &'static str,
    icon: u16,
    /// Percent of the life of others.
    tough: i32,
    pair: Pair,
}
const fn gym(name: &'static str, leader: &'static str, icon: u16, tough: i32, pair: Pair) -> Gym {
    Gym {
        name,
        leader,
        icon,
        tough,
        pair,
    }
}
/// The last one is the tournament, for those who have the badges of all the others.
#[rustfmt::skip]
static GYMS: [Gym; 7] = [
    gym("Terraforge", "Old Marl", 15264, 110, [("Boulder", [3216, 2702, 1742]), ("Thicket", [2032, 878, 1014])]),
    gym("Zephyrwing", "Ivy Gale", 15266, 105, [("Gust", [2762, 1540, 1232]), ("Kite", [1150, 4938, 876])]),
    gym("Abyssal Tide", "Captain Brine", 15268, 125, [("Riptide", [1394, 1378, 3166]), ("Barnacle", [5570, 4760, 3168])]),
    gym("Emberflare", "Ash Calloway", 15270, 135, [("Cinder", [900, 4664, 1998]), ("Flicker", [1576, 4254, 3686])]),
    gym("Stormcrag", "Thora Quill", 15272, 125, [("Squall", [1232, 882, 1948]), ("Crag", [3216, 2986, 3642])]),
    gym("Pyrodelve", "Digger Flint", 15274, 125, [("Scorch", [4664, 1892, 3646]), ("Mole", [2032, 1648, 878])]),
    gym("Grand Tournament", "Claw McFang", LEASH, 160, [("Fang", [1552, 2986, 1742]), ("Tsunami", [1394, 910, 5570])]),
];
const TOURNAMENT: usize = 6;
const ALL_BADGES: u8 = 0b11_1111;
/// Medals for the first win at a gym or in the tournament, and for one on a later day.
const FIRST: [u32; 2] = [5, 25];
const LATER: [u32; 2] = [1, 5];

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Foe {
    Trainer(Sign),
    Gym(usize),
    Player(AccountId),
}

/// A page about pets, and what to do before it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Page {
    Team,
    /// Lets the other pet begin.
    First,
    Bandage,
    Help,
    Gyms,
    Gym(usize),
    /// The shelf of a trainer, and what to buy first.
    Shop(Option<u16>),
    Fight(Foe),
    Battle,
    Play(Move),
    Forfeit,
    /// Invites a player, or answers them.
    Duel(String),
}

struct Fight {
    battle: Battle,
    /// Nobody for the server.
    who: [Option<AccountId>; 2],
    foe: Foe,
    world: WorldId,
    chosen: [Option<Move>; 2],
    /// When whoever has not chosen waits.
    until: u64,
    missed: [u8; 2],
    /// What happened since the last page.
    log: Vec<String>,
}
impl Fight {
    fn side(&self, account: AccountId) -> Option<usize> {
        self.who.iter().position(|w| *w == Some(account))
    }
    fn patience(&self) -> u64 {
        match self.foe {
            Foe::Player(_) => TURN,
            _ => PATIENCE,
        }
    }
    /// Plays all rounds that need no more answers. Whether there was one.
    fn advance(&mut self, now: u64) -> bool {
        let before = self.battle.now;
        while self.battle.end.is_none() {
            for side in [0, 1] {
                if self.chosen[side].is_none() {
                    self.chosen[side] = match self.who[side] {
                        None => Some(self.battle.choose(side)),
                        Some(_) if self.battle.idles(side) => Some(Move::Wait),
                        Some(_) => None,
                    };
                }
            }
            let [Some(a), Some(b)] = self.chosen else {
                break;
            };
            if self.battle.now == before {
                self.log.clear();
            }
            self.battle.play([a, b]);
            self.log.extend(self.battle.log.iter().cloned());
            self.chosen = [None; 2];
            self.until = now + self.patience();
        }
        let more = self.log.len().saturating_sub(LINES);
        self.log.drain(..more);
        self.battle.now != before
    }
}

/// Everything about pets that ends with the process.
#[derive(Default)]
pub(super) struct Fights {
    all: Vec<Fight>,
    /// Who was invited, by whom, and until when.
    invites: BTreeMap<AccountId, (AccountId, u64)>,
    /// What the ledger said last.
    leashes: BTreeMap<AccountId, Leash>,
}

impl Fights {
    /// What is only kept for players who are here.
    pub fn forget(&mut self, account: AccountId) {
        self.leashes.remove(&account);
        self.invites.remove(&account);
    }
}

fn icon(raw: u16) -> ComfortResult<ItemId> {
    item(raw.into())
}
fn named(raw: u16) -> String {
    let name = blocks::name(raw.into());
    name.unwrap_or("something".into()).into()
}
fn pet_name(kennel: &Kennel, n: usize, items: [u16; 3]) -> String {
    match kennel.names[n].as_str() {
        "" => some_name(items[0]).into(),
        name => name.into(),
    }
}
fn pet(kennel: &Kennel, n: usize, items: [u16; 3]) -> Option<Pet> {
    let pet = Pet::new(&pet_name(kennel, n, items), items)?;
    Some(pet.hurt_by(kennel.hurt[n]))
}
/// A name and what a pet is made of.
fn headline(pet: &Pet) -> RichText {
    let color = match pet.element() {
        powers::Element::Air => TextColor::Aqua,
        powers::Element::Earth => TextColor::Green,
        powers::Element::Fire => TextColor::Red,
        powers::Element::Water => TextColor::Blue,
    };
    RichText::new(format!("{}  ", pet.name)).colored(pet.element().name(), color)
}
fn life(d: DialogBuilder, pet: &Pet) -> ComfortResult<DialogBuilder> {
    let raw = icon(pet.powers[0].item)?;
    let label = format!("Life {} of {}", pet.life, pet.most);
    Ok(d.entry(raw, headline(pet))
        .progress(label, pet.life as u64, pet.most as u64))
}
fn line(power: &powers::Power) -> String {
    let every = match power.always() {
        true => String::new(),
        false => format!(" Every {} rounds.", battle::rounds(power.rest)),
    };
    format!("{}: {}.{every}", power.name, power.told())
}

fn cage_page(cage: &Cage, manages: bool, leash: &[(usize, String)]) -> ComfortResult<Dialog> {
    let mut d = card("card.cage", "Battle Pet Cage", CAGE.into())?;
    if let Some(first) = cage.powers.first().and_then(|raw| power(*raw)) {
        d = d.text(
            RichText::new(format!("{}  ", cage.name))
                .colored(first.element.name(), TextColor::Green),
        );
        for raw in &cage.powers {
            let about = power(*raw).map_or(String::new(), line);
            d = d.entry(icon(*raw)?, about);
        }
    } else {
        d = d.text("It is empty.");
    }
    if !manages {
        return d
            .text("Only the owner of this world opens it.")
            .close_button("Close")
            .build();
    }
    d = d.spacer();
    let missing = 3 - cage.powers.len().min(3);
    if missing > 0 {
        d = match cage.powers.is_empty() {
            true => d.text("Leashes, dinosaurs, sprites and many other things make a battle pet."),
            false => d.text(format!(
                "It needs {missing} more of the same element. Each costs its item and {SPLICE} gems. With CRISPR Technology any element fits."
            )),
        };
        let input = Input::item("critter", "Add a power", 0, "Choose an item for your pet");
        d = d
            .field(input)
            .push_button(Button::new("put", "Look at it", ButtonKind::Submit).tone(Tone::Primary));
    }
    if missing == 0 {
        d = d.push_button(act("leash", "Put it on my leash", Tone::Primary));
    }
    if cage.powers.is_empty() {
        for (n, name) in leash {
            let label = format!("Bring {name} back into the cage");
            d = d.push_button(act(&format!("bring.{n}"), &label, Tone::Plain));
        }
    } else {
        d = d
            .spacer()
            .field(Input::text("name", "Name", NAME).with_text(cage.name.clone()))
            .push_button(Button::new("write", "Rename", ButtonKind::Submit).tone(Tone::Plain));
        if cage.powers.len() > 1 {
            d = d.push_button(act("turn", "Use a Genetic Resequencer", Tone::Plain));
        }
        d = d.push_button(act("free", "Set it free", Tone::Danger));
    }
    d.close_button("Close").build()
}

/// Before an item is gone for good.
fn put_page(cage: &Cage, raw: u16) -> ComfortResult<Dialog> {
    let new = power(raw).ok_or_else(|| {
        let text = format!("{} would not make a good pet.", named(raw));
        ComfortError::conflict(text)
    })?;
    let mixes = cage.powers.first().and_then(|raw| power(*raw));
    let mixes = mixes.is_some_and(|first| first.element != new.element);
    let price = match (cage.powers.is_empty(), mixes) {
        (true, _) => named(raw),
        (_, false) => format!("{} and {SPLICE} gems", named(raw)),
        (_, true) => format!("{}, a CRISPR Technology and {SPLICE} gems", named(raw)),
    };
    card("card.caging", "Make a battle pet", CAGE.into())?
        .entry(
            icon(raw)?,
            format!("{} ({})", line(new), new.element.name()),
        )
        .text(format!("This costs {price}."))
        .notice(
            NoticeKind::Warning,
            "What is in a pet never comes out again.",
        )
        .push_button(act("yes", "Yes, do it!", Tone::Primary))
        .close_button("Cancel")
        .build()
}
fn free_page(cage: &Cage) -> ComfortResult<Dialog> {
    card("card.freeing", "Set it free", CAGE.into())?
        .text(format!(
            "{} leaves for ever, with all of its powers.",
            cage.name
        ))
        .notice(NoticeKind::Warning, "Nobody can bring it back.")
        .push_button(act("yes", "Let it go", Tone::Danger))
        .close_button("Cancel")
        .build()
}

fn to(page: Page) -> Place {
    Place::Pets(page)
}

fn team_page(
    pets: &[Option<Pet>; 2],
    kennel: &Kennel,
    worn: bool,
    told: Option<String>,
    now: u64,
) -> ComfortResult<Sheet> {
    let mut s = Sheet::new("pets", "Battle Pets", LEASH.into())?.when(told.is_some(), |s| {
        s.text(RichText::default().colored(told.unwrap_or_default(), TextColor::Green))
    });
    let there: Vec<_> = pets.iter().flatten().collect();
    if there.is_empty() {
        s = s
            .text("There is nobody on your leash yet.")
            .text("Put a Battle Pet Cage into your world, make a pet with three powers in it, and put it on a Battle Leash.");
    }
    for (n, pet) in pets.iter().enumerate() {
        let Some(pet) = pet else { continue };
        let mut failed = None;
        s = s.with(|d| match life(d.clone(), pet) {
            Ok(d) => d,
            Err(e) => {
                failed = Some(e);
                d
            }
        });
        if let Some(e) = failed {
            return Err(e);
        }
        if n == kennel.first && there.len() == 2 {
            s = s.text("It fights first.");
        }
        for power in pet.powers {
            s = s.text(line(power));
        }
        s = s.space();
    }
    let hurt = there.iter().any(|p| p.life < p.most);
    let bandages = kennel.bandages(now);
    let more = kennel.next_bandage(now);
    let more = more.map_or(String::new(), |ms| {
        format!(", one more in {}", duration(ms.div_ceil(60_000) * 60_000))
    });
    let badges = kennel.badges.count_ones();
    s = s
        .when(!there.is_empty(), |s| {
            s.text(format!(
                "Bandages: {bandages} of {}{more}",
                Kennel::BANDAGES
            ))
        })
        .when(hurt && bandages > 0, |s| {
            s.go("bandage", "Heal both with a bandage", to(Page::Bandage))
        })
        .when(there.len() == 2, |s| {
            s.go("first", "Let the other one begin", to(Page::First))
        })
        .when(!there.is_empty() && !worn, |s| {
            s.text("Wear your Battle Leash to fight.")
        })
        .space()
        .text(format!(
            "Badges: {badges} of 6. Fights won: {}.",
            kennel.wins
        ))
        .when(kennel.titles > 0, |s| {
            s.text(format!(
                "Champion of the Grand Tournament, {}x",
                kennel.titles
            ))
        })
        .go("gyms", "Gyms", to(Page::Gyms))
        .go("help", "How it works", to(Page::Help));
    Ok(s.types("back", "Back", Tone::Plain, "/profile"))
}

fn help_page() -> ComfortResult<Sheet> {
    let lines = [
        "Two pets are on a Battle Leash. One fights, the other one waits.",
        "A fight goes in rounds of two seconds. Both sides choose, then it happens: first swaps, then what protects or helps, then attacks.",
        "A swap ends everything that is on your pet, good or bad.",
        "Air beats water, water beats fire, fire beats earth, and earth beats air: 25% more damage, or 25% less.",
        "Lost life stays after a fight. A bandage heals both pets, and one more comes every hour, up to five.",
        "A Pet Trainer Whistle calls a trainer to your world. Whoever wins gets a medal, and trainers trade medals for things.",
        "The six gyms give badges, and with all of them you may enter the Grand Tournament.",
        "To fight a player, use your wrench on them or type /petbattle and their name.",
        "Whoever leaves the world or takes off the leash gives up.",
    ];
    let s = Sheet::new("pethelp", "Pet battles", LEASH.into())?;
    let s = lines.iter().fold(s, |s, line| s.text(*line));
    Ok(s.back(to(Page::Team)))
}

fn gyms_page(kennel: &Kennel) -> ComfortResult<Sheet> {
    let mut s = Sheet::new("gyms", "Gyms", LEASH.into())?
        .text("Beat the leader of a gym to earn its badge.");
    for (n, gym) in GYMS.iter().enumerate() {
        let state = match n {
            TOURNAMENT if kennel.titles > 0 => ", won",
            TOURNAMENT if kennel.badges != ALL_BADGES => ", needs all badges",
            TOURNAMENT => "",
            n if kennel.badges & 1 << n != 0 => ", badge earned",
            _ => "",
        };
        let label = format!("{}{state}", gym.name);
        s = s.go(&format!("gym.{n}"), &label, to(Page::Gym(n)));
    }
    Ok(s.back(to(Page::Team)))
}

fn gym_page(n: usize, kennel: &Kennel) -> ComfortResult<Sheet> {
    let gym = GYMS.get(n).ok_or_else(|| ComfortError::not_found("gym"))?;
    let shown = if blocks::exists(gym.icon.into()) {
        gym.icon
    } else {
        LEASH
    };
    let kind = usize::from(n == TOURNAMENT);
    let mut s = Sheet::new("gym", gym.name, shown.into())?.text(format!(
        "{} waits for you. The pets have {}% of the life of others.",
        gym.leader, gym.tough
    ));
    for (name, items) in &gym.pair {
        if let Some(pet) = Pet::new(name, *items) {
            let raw = icon(items[0])?;
            s = s.with(|d| d.entry(raw, headline(&pet)));
        }
    }
    let open = n != TOURNAMENT || kennel.badges == ALL_BADGES;
    let s = s
        .text(format!(
            "The first win gives {} medals, and one on another day {}.",
            FIRST[kind], LATER[kind]
        ))
        .space()
        .when(open, |s| {
            let label = format!("Challenge {}", gym.leader);
            let step = Step::Go(to(Page::Fight(Foe::Gym(n))));
            s.button("fight", &label, Tone::Primary, step)
        })
        .when(!open, |s| {
            s.text("Only those with all six badges may enter.")
        });
    Ok(s.back(to(Page::Gyms)))
}

fn shop_page(medals: u16, told: Option<String>) -> ComfortResult<Sheet> {
    let mut s = Sheet::new("petshop", "Trade medals", MEDAL.into())?
        .when(told.is_some(), |s| {
            s.text(RichText::default().colored(told.unwrap_or_default(), TextColor::Green))
        })
        .text(RichText::new("You have ").colored(format!("{medals} medals"), TextColor::Yellow));
    for (raw, count, price) in SHELF {
        if !blocks::exists(raw.into()) {
            continue;
        }
        let raw_icon = icon(raw)?;
        let note = match raw {
            CRISPR => "  mixes elements in a pet",
            RESEQUENCER => "  turns the powers of a pet",
            _ => "",
        };
        let line = RichText::new(named(raw)).colored(note, TextColor::Gray);
        s = s.with(|d| d.entry(raw_icon, line));
        let label = format!("{count} for {price} medals");
        s = match medals >= price {
            true => {
                let step = Step::Go(to(Page::Shop(Some(raw))));
                s.button(&format!("buy.{raw}"), &label, Tone::Primary, step)
            }
            false => s.text(label),
        };
    }
    Ok(s.back(to(Page::Team)))
}

fn trainer_page(place: &Sign, trainer: &Trainer, medals: u16, now: u64) -> ComfortResult<Sheet> {
    let left = trainer.until.saturating_sub(now);
    let mut s = Sheet::new("trainer", "Pet Trainer", TRAINER.into())?
        .text("Think your pets are tough? Show me, and I leave you a medal!");
    for (name, items) in trainer.pair() {
        if let Some(pet) = Pet::new(name, *items) {
            let raw = icon(items[0])?;
            s = s.with(|d| d.entry(raw, headline(&pet)));
        }
    }
    let s = s
        .text(format!(
            "Stays for {}. You have {medals} medals.",
            duration(left.div_ceil(60_000) * 60_000)
        ))
        .space()
        .button(
            "fight",
            "Battle me!",
            Tone::Primary,
            Step::Go(to(Page::Fight(Foe::Trainer(place.clone())))),
        )
        .go("shop", "Trade medals", to(Page::Shop(None)))
        .go("help", "How it works", to(Page::Help));
    Ok(s)
}

/// What one side sees. `waits` if it has chosen already.
fn battle_page(fight: &Fight, side: usize, note: Option<&str>) -> ComfortResult<Sheet> {
    let b = &fight.battle;
    let (own, foe) = (&b.teams[side], &b.teams[1 - side]);
    let title = format!("{} against {}", own.name, foe.name);
    let mut s = Sheet::new("battle", &title, LEASH.into())?.when(note.is_some(), |s| {
        s.text(RichText::default().colored(note.unwrap_or_default(), TextColor::Red))
    });
    let mut about = format!("Round {} of {}", b.round(), battle::LONGEST);
    if let Some((sky, left)) = b.sky() {
        about += &format!(". {} for {left} rounds: {}", sky.name(), sky.told());
    }
    s = s.text(about);
    for team in [foe, own] {
        let pet = team.front();
        // Checked first, because a part of a page cannot fail.
        icon(pet.powers[0].item)?;
        s = s.with(|d| life(d.clone(), pet).unwrap_or(d));
        let on = pet.told(b.now);
        s = s.when(!on.is_empty(), |s| {
            s.text(RichText::default().colored(on, TextColor::Yellow))
        });
        let back = team.back();
        s = s.text(match back.life {
            0 => format!("{} is knocked out.", back.name),
            n => format!("{} waits with {n} life.", back.name),
        });
    }
    s = s.space();
    for line in &fight.log {
        s = s.text(line.as_str());
    }
    s = s.space();
    if fight.chosen[side].is_some() {
        return Ok(s
            .text(format!("Waiting for {}.", foe.name))
            .go("again", "Look again", to(Page::Battle))
            .button(
                "forfeit",
                "Give up",
                Tone::Danger,
                Step::Go(to(Page::Forfeit)),
            ));
    }
    for (n, power) in own.front().powers.into_iter().enumerate() {
        let step = Move::Use(n);
        let every = battle::rounds(power.rest);
        s = match b.allows(side, step) {
            Ok(()) => {
                let label = format!("{}: {}", power.name, power.told());
                let step = Step::Go(to(Page::Play(step)));
                s.button(&format!("use.{n}"), &label, Tone::Primary, step)
            }
            Err(_) if power.always() => s.text(format!("{}: {}", power.name, power.told())),
            Err(_) => match b.rests(side, n) {
                0 => s.text(format!("{} cannot be used now.", power.name)),
                left => s.text(format!(
                    "{} rests for {left} of {every} rounds.",
                    power.name
                )),
            },
        };
    }
    let label = format!("Swap to {}", own.back().name);
    Ok(s.when(b.allows(side, Move::Swap).is_ok(), |s| {
        s.go("swap", &label, to(Page::Play(Move::Swap)))
    })
    .go("wait", "Wait a round", to(Page::Play(Move::Wait)))
    .button(
        "forfeit",
        "Give up",
        Tone::Danger,
        Step::Go(to(Page::Forfeit)),
    ))
}

fn result_page(fight: &Fight, side: usize, prize: &str) -> ComfortResult<Sheet> {
    let (text, color) = match fight.battle.end {
        Some(End::Won(who)) if who == side => ("You won!", TextColor::Green),
        Some(End::Won(_)) => ("You lost.", TextColor::Red),
        _ => ("Nobody won.", TextColor::Yellow),
    };
    let mut s = Sheet::new("battled", "Pet battle", LEASH.into())?
        .text(RichText::default().colored(text, color))
        .when(!prize.is_empty(), |s| s.text(prize))
        .space();
    for line in &fight.log {
        s = s.text(line.as_str());
    }
    Ok(s.back(to(Page::Team)))
}

/// Shows a pet on the leash of a player.
fn frame(player: PlayerId, raw: u16) -> Vec<u8> {
    let mut out = vec![0u8; 61];
    (out[0], out[4]) = (4, 33);
    out[8..12].copy_from_slice(&(player.get() as u32).to_le_bytes());
    out[52..56].copy_from_slice(&u32::from(raw).to_le_bytes());
    out
}

fn missing() -> ComfortError {
    ComfortError::not_found("player")
}

impl Connections {
    fn kennel(&self, account: AccountId) -> Kennel {
        self.hub.kennels.newest().of(account)
    }
    fn keep_kennel(&mut self, account: AccountId, kennel: Kennel) -> ComfortResult<()> {
        let mut next = self.hub.kennels.newest().clone();
        next.set(account, kennel);
        let then = Follow {
            account: Some(account),
            ..Follow::default()
        };
        self.hub.kennels.change(next, then)
    }
    pub(super) fn wears_leash(&self, slot: usize) -> bool {
        self.worn[slot].contains(&LEASH)
    }
    /// Reads again who is on the leash of a player.
    pub(super) async fn learn_leash(&mut self, account: AccountId) {
        let leash = self.ledger.leash(account).await;
        self.hub.fights.leashes.insert(account, leash);
    }
    /// The packet that shows the pet of a player to everyone.
    pub(super) fn leashed(&self, slot: usize, player: PlayerId) -> Option<Vec<u8>> {
        if !self.wears_leash(slot) {
            return None;
        }
        let account = self.writers[slot]?;
        let leash = self.hub.fights.leashes.get(&account)?;
        let fights = self.fight_of(account).map(|(at, side)| {
            let fight = &self.hub.fights.all[at];
            fight.battle.teams[side].out
        });
        let first = fights.unwrap_or(self.kennel(account).first).min(1);
        let items = leash[first].or(leash[1 - first])?;
        Some(frame(player, items[0]))
    }
    /// Everyone sees the pet that a player has now.
    pub(super) fn show_pet(&mut self, state: &EngineState, slot: usize) {
        if let Some((player, world)) = self.here(state, slot) {
            if let Some(packet) = self.leashed(slot, player) {
                self.show(state, &world, &packet);
            }
        }
    }
    fn fight_of(&self, account: AccountId) -> Option<(usize, usize)> {
        let all = self.hub.fights.all.iter().enumerate();
        all.into_iter()
            .find_map(|(n, fight)| Some((n, fight.side(account)?)))
    }

    // Cages.

    pub(super) fn show_cage(
        &mut self,
        slot: usize,
        account: AccountId,
        place: Sign,
        cage: &Cage,
        manages: bool,
    ) {
        let kennel = self.kennel(account);
        let leash = self.hub.fights.leashes.get(&account);
        let leash = leash.copied().unwrap_or_default();
        let names: Vec<_> = leash
            .iter()
            .enumerate()
            .filter_map(|(n, items)| Some((n, pet_name(&kennel, n, (*items)?))))
            .collect();
        self.show_card(slot, cage_page(cage, manages, &names), View::Cage(place));
    }
    /// An item on a cage. It is gone afterwards, so there is a question first.
    pub(super) async fn use_on_cage(
        &mut self,
        slot: usize,
        account: AccountId,
        place: Sign,
        raw: u16,
    ) -> ComfortResult<()> {
        if raw == RESEQUENCER {
            self.show_card(slot, turn_page(), View::Caging(place, raw));
            return Ok(());
        }
        let action = crate::permissions::WorldAction::ManageSettings;
        self.ledger
            .may(account, &place.world, action, place.place)
            .await?;
        let Some(Words::Cage(cage)) = self.ledger.words(&place.world, place.place).await else {
            return Err(ComfortError::conflict("It is gone."));
        };
        let dialog = put_page(&cage, raw)?;
        self.show_card(slot, Ok(dialog), View::Caging(place, raw));
        Ok(())
    }
    pub(super) async fn answer_cage(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
        (action, values): (&str, &Values),
    ) -> ComfortResult<()> {
        let act = match action {
            "put" => {
                let raw = values.number("critter").unwrap_or(0);
                let raw = u16::try_from(raw).unwrap_or(0);
                return self.use_on_cage(slot, account, place, raw).await;
            }
            "free" => {
                let words = self.ledger.words(&place.world, place.place).await;
                if let Some(Words::Cage(cage)) = words {
                    self.show_card(slot, free_page(&cage), View::Freeing(place));
                }
                return Ok(());
            }
            "write" => Act::Name(values.text("name")?.to_owned()),
            "leash" => Act::Leash,
            "turn" => Act::Turn,
            _ => {
                let n = action.strip_prefix("bring.").and_then(|n| n.parse().ok());
                let Some(n) = n.filter(|n: &usize| *n < 2) else {
                    return Ok(());
                };
                let kennel = self.kennel(account);
                let leash = self.ledger.leash(account).await;
                let items = leash[n].ok_or_else(|| ComfortError::conflict("It is gone."))?;
                Act::Bring(n, pet_name(&kennel, n, items), kennel.hurt[n])
            }
        };
        self.change_cage(state, slot, account, place, act).await
    }
    pub(super) async fn change_cage(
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
        if self.fight_of(account).is_some() {
            return Err(ComfortError::conflict("Finish your battle first."));
        }
        let at = (place.place, place.raw);
        let done = self
            .ledger
            .cage_later(account, &place.world, at, act)
            .await?;
        self.sync(state, account).await?;
        self.undress(state, slot);
        if let Some((n, pet)) = &done.leash {
            let mut kennel = self.kennel(account);
            let pet = pet.clone().unwrap_or_default();
            (kennel.names[*n], kennel.hurt[*n]) = (pet.name, pet.hurt);
            self.keep_kennel(account, kennel)?;
            self.learn_leash(account).await;
            self.show_pet(state, slot);
        }
        let (x, y) = place.place;
        let there = signs::attachment(place.raw, &Words::Cage(done.cage));
        let mut changes = vec![
            tools::Change::Tile {
                world: place.world,
                place: place.place,
                frame: tools::tile_frame(x, y, done.cell, Some(&there)),
                experience: 0,
                seen: Vec::new(),
            },
            tools::Change::Answer(done.text),
        ];
        changes.extend(done.purse.map(tools::Change::Purse));
        self.told_later(account, done.ticket, changes);
        Ok(())
    }
    fn told_later(&mut self, account: AccountId, ticket: u64, changes: Vec<tools::Change>) {
        let all = changes.into_iter().map(|change| tools::Unconfirmed {
            ticket,
            account,
            change,
        });
        self.unconfirmed.extend(all);
    }

    // Trainers and fights.

    pub(super) async fn show_trainer(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
        trainer: &Trainer,
    ) -> ComfortResult<()> {
        let now = ledger::now_ms();
        if now >= trainer.until {
            let at = (place.place, place.raw);
            let gone = self.ledger.dismiss_later(account, &place.world, at, false);
            let (cell, ticket, _) = gone.await?;
            self.leaves(state, account, &place, cell, ticket);
            return Err(ComfortError::conflict("The trainer went home."));
        }
        let medals = self.medals(account).await?;
        let (dialog, view) = trainer_page(&place, trainer, medals, now)?.finish()?;
        self.show_card(slot, Ok(dialog), view);
        Ok(())
    }
    /// The tile of a trainer is empty now.
    fn leaves(
        &mut self,
        state: &mut EngineState,
        account: AccountId,
        place: &Sign,
        cell: TileCell,
        ticket: u64,
    ) {
        let (x, y) = place.place;
        if let Some(map) = state.worlds.get_mut(&place.world) {
            let _ = map.set_tile(x, y, cell);
        }
        let tile = tools::Change::Tile {
            world: place.world.clone(),
            place: place.place,
            frame: tools::tile_frame(x, y, cell, None),
            experience: 0,
            seen: Vec::new(),
        };
        self.told_later(account, ticket, vec![tile]);
    }
    async fn medals(&self, account: AccountId) -> ComfortResult<u16> {
        let (bag, _, _) = self.ledger.bag(account).await?;
        Ok(bag.iter().find(|b| b.0 == MEDAL).map_or(0, |b| b.1))
    }

    async fn team(&mut self, slot: usize, account: AccountId) -> ComfortResult<Team> {
        let refuse = |why: &str| ComfortError::conflict(why);
        if !self.wears_leash(slot) {
            return Err(refuse("Wear your Battle Leash first!"));
        }
        self.learn_leash(account).await;
        let kennel = self.kennel(account);
        let leash = self.hub.fights.leashes.get(&account).copied();
        let [Some(a), Some(b)] = leash.unwrap_or_default() else {
            return Err(refuse("You need two pets on your Battle Leash!"));
        };
        let pets = (pet(&kennel, 0, a), pet(&kennel, 1, b));
        let (Some(a), Some(b)) = pets else {
            return Err(refuse("One of your pets cannot fight."));
        };
        let name = self.name_of(slot);
        Team::new(&name, [a, b], kennel.first.min(1))
            .ok_or_else(|| refuse("Both of your pets are worn out. Use a bandage first!"))
    }

    /// Draws or does what a page about pets asks for.
    pub(super) async fn pets(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        page: &Page,
    ) -> ComfortResult<Sheet> {
        let now = ledger::now_ms();
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        let fights = self.fight_of(account);
        match page {
            Page::Help => help_page(),
            Page::Gyms => gyms_page(&self.kennel(account)),
            Page::Gym(n) => gym_page(*n, &self.kennel(account)),
            Page::Shop(bought) => self.trade_medals(state, slot, account, *bought).await,
            Page::Battle | Page::Play(_) | Page::Forfeit => {
                let Some((at, side)) = fights else {
                    return self.team_sheet(slot, account, None, now).await;
                };
                self.play(state, (at, side), page, now).await
            }
            // Whoever closed the page of a fight finds it again.
            _ if fights.is_some() => {
                let (at, side) = fights.unwrap_or_default();
                battle_page(&self.hub.fights.all[at], side, None)
            }
            Page::Team => self.team_sheet(slot, account, None, now).await,
            Page::First => {
                let mut kennel = self.kennel(account);
                kennel.first = 1 - kennel.first.min(1);
                self.keep_kennel(account, kennel)?;
                self.learn_leash(account).await;
                self.show_pet(state, slot);
                self.team_sheet(slot, account, None, now).await
            }
            Page::Bandage => {
                let mut kennel = self.kennel(account);
                if kennel.hurt == [0; 2] {
                    return refuse("Your pets are fine.");
                }
                if !kennel.bandage(now) {
                    return refuse("You have no bandage left. One more comes every hour.");
                }
                self.keep_kennel(account, kennel)?;
                let told = "Your pets feel great again!".to_owned();
                self.team_sheet(slot, account, Some(told), now).await
            }
            Page::Fight(foe) => self.begin(state, slot, account, foe, now).await,
            Page::Duel(name) => self.duel(state, slot, account, name, now).await,
        }
    }
    async fn team_sheet(
        &mut self,
        slot: usize,
        account: AccountId,
        told: Option<String>,
        now: u64,
    ) -> ComfortResult<Sheet> {
        self.learn_leash(account).await;
        let kennel = self.kennel(account);
        let leash = self.hub.fights.leashes.get(&account).copied();
        let leash = leash.unwrap_or_default();
        let pets = [0, 1].map(|n: usize| pet(&kennel, n, leash[n]?));
        team_page(&pets, &kennel, self.wears_leash(slot), told, now)
    }

    async fn trade_medals(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        bought: Option<u16>,
    ) -> ComfortResult<Sheet> {
        let mut told = None;
        if let Some(raw) = bought {
            if self.deal_of(account).is_some() {
                return Err(ComfortError::conflict("Finish your trade first."));
            }
            let shelf = SHELF.iter().find(|s| s.0 == raw);
            let (_, count, price) = *shelf.ok_or_else(|| ComfortError::not_found("item"))?;
            let ticket = self
                .ledger
                .barter_later(account, (MEDAL, price.into()), (raw, count.into()))
                .await?;
            self.sync(state, account).await?;
            self.undress(state, slot);
            let text = format!("You got {count} {} for {price} medals.", named(raw));
            self.told_later(account, ticket, vec![tools::Change::Bag(text.clone())]);
            told = Some(text);
        }
        shop_page(self.medals(account).await?, told)
    }

    async fn begin(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        foe: &Foe,
        now: u64,
    ) -> ComfortResult<Sheet> {
        let refuse = |why: &str| ComfortError::conflict(why);
        let (_, world) = self.here(state, slot).ok_or_else(missing)?;
        let (name, pair, tough) = match foe {
            Foe::Gym(n) => {
                let gym = GYMS.get(*n).ok_or_else(missing)?;
                if *n == TOURNAMENT && self.kennel(account).badges != ALL_BADGES {
                    return Err(refuse("Only those with all six badges may enter."));
                }
                (gym.leader, &gym.pair, gym.tough)
            }
            Foe::Trainer(place) => {
                self.near(state, slot, place)?;
                let words = self.ledger.words(&place.world, place.place).await;
                let Some(Words::Trainer(trainer)) = words else {
                    return Err(refuse("The trainer is gone."));
                };
                if self.hub.fights.all.iter().any(|f| f.foe == *foe) {
                    return Err(refuse("The trainer fights somebody else. Wait a moment."));
                }
                ("Pet Trainer", trainer.pair(), 100)
            }
            Foe::Player(_) => return Err(missing()),
        };
        let own = self.team(slot, account).await?;
        let pets = [0, 1].map(|n: usize| Pet::new(pair[n].0, pair[n].1));
        let [Some(a), Some(b)] = pets else {
            return Err(ComfortError::internal("pets of a trainer"));
        };
        let pets = [a.tougher(tough), b.tougher(tough)];
        let theirs = Team::new(name, pets, 0).ok_or_else(missing)?;
        let who = [Some(account), None];
        let at = self.fights(state, [own, theirs], (who, foe.clone()), world, now);
        battle_page(&self.hub.fights.all[at], 0, None)
    }
    /// Puts a new fight on the list and shows the pets.
    fn fights(
        &mut self,
        state: &EngineState,
        teams: [Team; 2],
        (who, foe): ([Option<AccountId>; 2], Foe),
        world: WorldId,
        now: u64,
    ) -> usize {
        let mut fight = Fight {
            battle: Battle::new(teams, self.farm.below(u64::MAX)),
            who,
            foe,
            world,
            chosen: [None; 2],
            until: 0,
            missed: [0; 2],
            log: vec!["The battle begins!".into()],
        };
        fight.until = now + fight.patience();
        self.hub.fights.all.push(fight);
        for account in who.into_iter().flatten() {
            if let Some(i) = self.slot_of(account) {
                self.show_pet(state, i);
            }
        }
        self.hub.fights.all.len() - 1
    }

    async fn duel(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        name: &str,
        now: u64,
    ) -> ComfortResult<Sheet> {
        let refuse = |why: &str| ComfortError::conflict(why);
        let absent = || ComfortError::not_found("this player is not here");
        let (_, world) = self.here(state, slot).ok_or_else(missing)?;
        let other = (0..LIMIT).find(|i| {
            let named = self.native_names[*i].as_deref();
            named.is_some_and(|n| n.eq_ignore_ascii_case(name))
                && self.here(state, *i).is_some_and(|(_, w)| w == world)
        });
        let other = other.filter(|i| *i != slot).ok_or_else(absent)?;
        let them = self.writers[other].ok_or_else(absent)?;
        let own = self.team(slot, account).await?;
        if self.fight_of(them).is_some() {
            return Err(refuse("That player is in a battle."));
        }
        let invite = self.hub.fights.invites.get(&account).copied();
        if invite.is_some_and(|(by, until)| by == them && now < until) {
            self.hub.fights.invites.remove(&account);
            let theirs = self
                .team(other, them)
                .await
                .map_err(|_| refuse("That player is not ready for a battle any more."))?;
            let who = [Some(them), Some(account)];
            let foe = Foe::Player(them);
            let at = self.fights(state, [theirs, own], (who, foe), world, now);
            let sheet = battle_page(&self.hub.fights.all[at], 0, None)?;
            let (dialog, view) = sheet.finish()?;
            self.show_card(other, Ok(dialog), view);
            return battle_page(&self.hub.fights.all[at], 1, None);
        }
        if !self.wears_leash(other) {
            return Err(refuse("That player wears no Battle Leash."));
        }
        let me = self.name_of(slot);
        let shown = self.name_of(other);
        self.hub
            .fights
            .invites
            .insert(them, (account, now + INVITED));
        // Somebody who ignores this player hears nothing, and the player learns nothing.
        if !self.hub.relations.ignores(them, account) {
            let from = self.native_names[slot].clone().unwrap_or_default();
            let offer = Sheet::new("duel", "Pet battle", LEASH.into()).map(|s| {
                s.text(format!("{me} wants a pet battle with you!"))
                    .text("Both sides keep all that they have. Only life is lost.")
                    .button(
                        "accept",
                        "Battle!",
                        Tone::Primary,
                        Step::Go(to(Page::Duel(from))),
                    )
            });
            self.show_offer(other, offer);
            self.tell(
                them,
                &format!("{me} wants a pet battle. To start, type /petbattle {me}"),
            );
        }
        Ok(Sheet::new("dueled", "Pet battle", LEASH.into())?
            .text(format!("{shown} has a minute to answer."))
            .back(to(Page::Team)))
    }

    async fn play(
        &mut self,
        state: &mut EngineState,
        (at, side): (usize, usize),
        page: &Page,
        now: u64,
    ) -> ComfortResult<Sheet> {
        let fight = &mut self.hub.fights.all[at];
        match page {
            Page::Play(step) => {
                if fight.chosen[side].is_some() {
                    return battle_page(fight, side, None);
                }
                if let Err(why) = fight.battle.allows(side, *step) {
                    return battle_page(fight, side, Some(why));
                }
                fight.chosen[side] = Some(*step);
                fight.missed[side] = 0;
            }
            Page::Forfeit => fight.battle.give_up(side),
            _ => return battle_page(fight, side, None),
        }
        let fight = self.hub.fights.all.swap_remove(at);
        let sheet = self.goes_on(state, fight, Some(side), now).await?;
        sheet.ok_or_else(missing)
    }

    /// Plays what can be played, and shows it to everyone in the fight except for `asked`, whose
    /// page is returned.
    async fn goes_on(
        &mut self,
        state: &mut EngineState,
        mut fight: Fight,
        asked: Option<usize>,
        now: u64,
    ) -> ComfortResult<Option<Sheet>> {
        let out = |fight: &Fight| [0, 1].map(|side: usize| fight.battle.teams[side].out);
        let before = out(&fight);
        let ended = fight.battle.end.is_some();
        if ended {
            fight.log.clone_from(&fight.battle.log);
        }
        let news = fight.advance(now) || ended;
        let after = out(&fight);
        let over = fight.battle.end.is_some();
        let prizes = match over {
            true => self.settle(state, &fight, now).await,
            false => Default::default(),
        };
        let mut answer = None;
        for side in [0, 1] {
            let Some(account) = fight.who[side] else {
                continue;
            };
            if asked != Some(side) && !news {
                continue;
            }
            let sheet = match over {
                true => result_page(&fight, side, &prizes[side]),
                false => battle_page(&fight, side, None),
            };
            if asked == Some(side) {
                answer = Some(sheet?);
            } else if let Some(i) = self.slot_of(account) {
                let (dialog, view) = sheet?.finish()?;
                self.show_card(i, Ok(dialog), view);
            }
        }
        let who = fight.who;
        if !over {
            self.hub.fights.all.push(fight);
        }
        for side in [0, 1]
            .into_iter()
            .filter(|n| over || before[*n] != after[*n])
        {
            if let Some(i) = who[side].and_then(|account| self.slot_of(account)) {
                self.show_pet(state, i);
            }
        }
        Ok(answer)
    }

    /// Keeps the life that is left, and gives prizes. What each side reads about it.
    async fn settle(&mut self, state: &mut EngineState, fight: &Fight, now: u64) -> [String; 2] {
        let mut told = [String::new(), String::new()];
        let won = match fight.battle.end {
            Some(End::Won(side)) => Some(side),
            _ => None,
        };
        for side in [0, 1] {
            let Some(account) = fight.who[side] else {
                continue;
            };
            let mut kennel = self.kennel(account);
            kennel.hurt = [0, 1].map(|n: usize| {
                let pet = &fight.battle.teams[side].pets[n];
                pet.most - pet.life
            });
            let mut medals = 0;
            let mut experience = 0;
            if won == Some(side) {
                kennel.wins += 1;
                experience = 20;
                if let Foe::Gym(n) = fight.foe {
                    let kind = usize::from(n == TOURNAMENT);
                    let new = match n {
                        TOURNAMENT => kennel.titles == 0,
                        n => kennel.badges & 1 << n == 0,
                    };
                    if kennel.prize(n, now) || new {
                        medals = if new { FIRST[kind] } else { LATER[kind] };
                        experience = 50;
                    }
                    match n {
                        TOURNAMENT => kennel.titles += 1,
                        n => kennel.badges |= 1 << n,
                    }
                    told[side] = match (new, n) {
                        (true, TOURNAMENT) => "You are the champion!".into(),
                        (true, n) => format!("You earned the {} Badge!", GYMS[n].name),
                        _ => String::new(),
                    };
                    if medals == 0 {
                        told[side] = "There is one prize a day here.".into();
                    }
                }
            }
            if self.keep_kennel(account, kennel).is_err() {
                eprintln!("qa pets not kept");
            }
            if won != Some(side) {
                continue;
            }
            let prize = match &fight.foe {
                Foe::Trainer(place) => {
                    let at = (place.place, place.raw);
                    let gone = self.ledger.dismiss_later(account, &place.world, at, true);
                    gone.await.map(|(cell, ticket, fits)| {
                        self.leaves(state, account, place, cell, ticket);
                        (ticket, u32::from(fits))
                    })
                }
                _ if medals > 0 => {
                    let given = self.ledger.catch_later(account, (MEDAL, medals)).await;
                    given
                }
                _ => {
                    self.learn(state, account, experience);
                    continue;
                }
            };
            match prize {
                Ok((ticket, count)) => {
                    let text = match count {
                        0 => "You have no room for more medals.".to_owned(),
                        1 => "You got a Pet Trainer Medal!".to_owned(),
                        n => format!("You got {n} Pet Trainer Medals!"),
                    };
                    let _ = self.sync(state, account).await;
                    self.told_later(account, ticket, vec![tools::Change::Bag(text.clone())]);
                    told[side] = format!("{} {text}", told[side]).trim().into();
                }
                Err(e) if e.kind() == ErrorKind::LimitExceeded => {
                    told[side] += " You have no room for medals.";
                }
                Err(_) => told[side] += " The trainer is gone, and so is the medal.",
            }
            self.learn(state, account, experience);
        }
        if let (Some(side), Foe::Player(_)) = (won, &fight.foe) {
            let teams = &fight.battle.teams;
            let (best, other) = (&teams[side].name, &teams[1 - side].name);
            let text = format!("{best} won a pet battle against {other}!");
            self.show(state, &fight.world, &logon::console(&text));
        }
        told
    }

    /// Ends the fights of those who left, and goes on without those who do not answer.
    pub(super) async fn fights_step(&mut self, state: &mut EngineState, now: u64) {
        self.hub.fights.invites.retain(|_, i| now < i.1);
        if self.hub.fights.all.is_empty() {
            return;
        }
        for mut fight in std::mem::take(&mut self.hub.fights.all) {
            let mut late = false;
            for side in [0, 1] {
                let Some(account) = fight.who[side] else {
                    continue;
                };
                let stays = self.slot_of(account).is_some_and(|i| {
                    let here = self.here(state, i).is_some_and(|h| h.1 == fight.world);
                    here && self.wears_leash(i)
                });
                if now >= fight.until && fight.chosen[side].is_none() {
                    fight.chosen[side] = Some(Move::Wait);
                    fight.missed[side] += 1;
                    late = true;
                }
                if !stays || fight.missed[side] >= MISSES {
                    fight.battle.give_up(side);
                }
            }
            if !late && fight.battle.end.is_none() {
                self.hub.fights.all.push(fight);
            } else if self.goes_on(state, fight, None, now).await.is_err() {
                eprintln!("qa pet battle not shown");
            }
        }
    }
}

fn turn_page() -> ComfortResult<Dialog> {
    card("card.turning", "Genetic Resequencer", RESEQUENCER.into())?
        .text("The second power of the pet becomes its first, and the first its last. So it looks different, and may change its element.")
        .text("This uses up the resequencer.")
        .push_button(act("yes", "Do it", Tone::Primary))
        .close_button("Cancel")
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};

    fn drawn(sheet: ComfortResult<Sheet>) -> String {
        let (dialog, _) = sheet.unwrap().finish().unwrap();
        NativeRenderer.render(&dialog, "kd_1").unwrap()
    }
    fn team(name: &str, pair: &Pair) -> Team {
        let pets = [0, 1].map(|n: usize| Pet::new(pair[n].0, pair[n].1).unwrap());
        Team::new(name, pets, 0).unwrap()
    }
    fn fight(who: [Option<AccountId>; 2]) -> Fight {
        let teams = [team("Alpha", &TEAMS[0]), team("Trainer", &TEAMS[1])];
        Fight {
            battle: Battle::new(teams, 5),
            who,
            foe: Foe::Gym(0),
            world: WorldId::parse("GYM").unwrap(),
            chosen: [None; 2],
            until: 0,
            missed: [0; 2],
            log: Vec::new(),
        }
    }
    fn who(n: u64) -> Option<AccountId> {
        AccountId::new(n)
    }

    #[test]
    fn all_pets_of_trainers_and_gyms_can_fight() {
        let pairs = TEAMS.iter().chain(GYMS.iter().map(|g| &g.pair));
        for (name, items) in pairs.flatten() {
            let pet = Pet::new(name, *items).unwrap_or_else(|| panic!("{name}"));
            assert!(pet.powers.iter().all(|p| !p.always()), "{name}");
            let same = pet.powers.iter().filter(|p| p.element == pet.element());
            assert_eq!(same.count(), 3, "{name}");
        }
        assert!(SHELF.windows(2).all(|s| s[0].2 <= s[1].2));
        assert!(made().all(|raw| !goods().any(|g| g == raw)));
        assert!(is_for_cage(3670) && is_for_cage(1742) && !is_for_cage(2));
        assert!(NAMES.iter().all(|n| n.len() <= 16));
    }

    /// Both sides choose as the server does, so a player who thinks does better.
    #[test]
    fn everyone_can_be_beaten_and_nobody_gives_up_at_once() {
        let strong: Pair = [("Rex", [1552, 3216, 1742]), ("Tweety", [2762, 1540, 876])];
        let own: Vec<&Pair> = TEAMS.iter().chain([&strong]).collect();
        // Percent of fights that all these teams win.
        let share = |pair: &Pair, tough| {
            let mut wins = 0;
            for seed in 0..700u64 {
                let pets = [0, 1].map(|n: usize| Pet::new(pair[n].0, pair[n].1).unwrap());
                let foe = Team::new("Foe", pets.map(|p| p.tougher(tough)), 0).unwrap();
                let own = team("Own", own[seed as usize % own.len()]);
                let mut b = Battle::new([own, foe], seed);
                while b.end.is_none() {
                    let steps = [b.choose(0), b.choose(1)];
                    b.play(steps);
                }
                wins += u32::from(b.end == Some(End::Won(0)));
            }
            wins / 7
        };
        let trainers = TEAMS.map(|pair| share(&pair, 100));
        let gyms = GYMS.each_ref().map(|g| share(&g.pair, g.tough));
        println!("trainers {trainers:?}, gyms {gyms:?}");
        assert!(
            trainers.iter().all(|n| (25..=90).contains(n)),
            "{trainers:?}"
        );
        assert!(gyms.iter().all(|n| (15..=80).contains(n)), "{gyms:?}");
    }

    #[test]
    fn a_choice_against_the_server_is_a_round_and_one_against_a_player_waits() {
        let mut f = fight([who(1), None]);
        assert!(!f.advance(10));
        f.chosen[0] = Some(Move::Use(0));
        assert!(f.advance(10));
        assert_eq!(
            (f.battle.now, f.chosen[0], f.until),
            (2, None, 10 + PATIENCE)
        );
        assert!(!f.log.is_empty() && f.log.len() <= LINES);
        let mut f = fight([who(1), who(2)]);
        f.foe = Foe::Player(who(1).unwrap());
        f.chosen[0] = Some(Move::Use(0));
        assert!(!f.advance(10));
        let page = drawn(battle_page(&f, 0, None));
        assert!(page.contains("Waiting for Trainer") && !page.contains("|use.0|"));
        let page = drawn(battle_page(&f, 1, None));
        assert!(
            page.contains("|use.0|") && page.contains("Rumble"),
            "{page}"
        );
        // It does not tell what the other side has chosen.
        assert!(!page.contains("chosen"));
        f.chosen[1] = Some(Move::Swap);
        assert!(f.advance(10));
        assert_eq!((f.battle.now, f.until), (2, 10 + TURN));
        f.battle.give_up(1);
        assert!(drawn(result_page(&f, 0, "A medal")).contains("You won!"));
        assert!(drawn(result_page(&f, 1, "")).contains("You lost."));
    }

    #[test]
    fn pages_offer_what_is_possible() {
        let mut cage = Cage::default();
        let draw = |d: ComfortResult<Dialog>| NativeRenderer.render(&d.unwrap(), "kd_1").unwrap();
        let page = |cage: &Cage, manages| draw(cage_page(cage, manages, &[(0, "Rex".into())]));
        assert!(page(&cage, true).contains("Bring Rex back"));
        assert!(!page(&cage, false).contains("critter"));
        cage.powers = vec![1742, 878];
        cage.name = "Moss".into();
        let two = page(&cage, true);
        assert!(
            two.contains("1 more of the same element") && two.contains("|turn|"),
            "{two}"
        );
        assert!(!two.contains("|leash|") && !two.contains("Bring"));
        cage.powers.push(2032);
        assert!(page(&cage, true).contains("|leash|"));
        assert!(draw(put_page(&cage, 876)).contains("CRISPR"));
        assert!(put_page(&cage, 2).is_err());
        let bytes = cage.bytes();
        assert_eq!((bytes[0], bytes[1], &bytes[3..7]), (36, 4, &b"Moss"[..]));
        assert_eq!(bytes.len(), 7 + 12);
        assert_eq!(bytes[7..11], 1742u32.to_le_bytes());
        let trainer = Trainer::new(7);
        assert_eq!(trainer.bytes().len(), 1 + 2 + 11 + 4 + 8 + 4);
        for words in [Words::Trainer(trainer), Words::Cage(Cage::default())] {
            assert_eq!(Words::read(&words.detail()), Some(words));
        }

        let mut kennel = Kennel::default();
        let pets = [None, None];
        let empty = drawn(team_page(&pets, &kennel, true, None, 5));
        assert!(empty.contains("nobody on your leash") && !empty.contains("Bandages"));
        kennel.hurt = [40, 0];
        let pets = [
            pet(&kennel, 0, [1742, 878, 2032]),
            pet(&kennel, 1, [876, 882, 1150]),
        ];
        let page = drawn(team_page(&pets, &kennel, false, None, 5));
        for text in [
            "Life 60 of 100",
            "|bandage|",
            "|first|",
            "Wear your Battle Leash",
        ] {
            assert!(page.contains(text), "{text}: {page}");
        }
        assert!(drawn(gym_page(TOURNAMENT, &kennel)).contains("Only those with all six"));
        kennel.badges = ALL_BADGES;
        assert!(drawn(gym_page(TOURNAMENT, &kennel)).contains("|fight|"));
        assert!(gym_page(7, &kennel).is_err());
        assert!(drawn(gyms_page(&kennel)).contains("badge earned"));
        drawn(help_page());
    }

    #[test]
    fn a_pet_is_shown_by_its_player_and_first_item() {
        let shown = frame(PlayerId::new(3).unwrap(), 1742);
        assert_eq!((shown[4], shown[8], shown.len()), (33, 3, 61));
        assert_eq!(shown[52..54], 1742u16.to_le_bytes());
    }
}
