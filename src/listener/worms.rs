//! Silkworms. One is a tile with the times at which it was fed, so it needs no timer and grows,
//! falls ill and dies while the server is down. What it does comes from Wureta.
use super::cards::{card, item, View};
use super::signs::{self, Sign, Words};
use super::*;
use crate::dialogs::{Button, ButtonKind, Dialog, Input, Tone, Values};
use crate::text::{format::duration, TextRules};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

pub(super) const WORM: u16 = 3316;
pub(super) const PRICE: u16 = 150;
/// In one world.
pub(super) const MOST: usize = 40;

const ANTIDOTE: u16 = 782;
const WATER: u16 = 822;
/// Food that leaves the color as it is.
const GRUEL: u16 = 4410;
const SOUL: u16 = 3896;
const TOY: u16 = 3410;
pub(super) const LEASH: u16 = 3628;
const SADDLE: u16 = 3630;
/// What the store sells for them, and for how many gems a pack. The sweets are the only food for
/// two of the colors, and the juice makes the next harvest a full one.
pub(super) const SUPPLIES: [(u16, u16); 5] = [
    (ANTIDOTE, 20),
    (TOY, 25),
    (BUBBLE_GUM, 10),
    (LOLLIPOP, 10),
    (SPIKE_JUICE, 40),
];
const BUBBLE_GUM: u16 = 1772;
const LOLLIPOP: u16 = 3406;
const SPIKE_JUICE: u16 = 1662;

/// Names and looks, in the order of the threads from 3318 on.
const COLORS: [(&str, [u8; 3]); 9] = [
    ("Red", [220, 30, 30]),
    ("Green", [40, 190, 50]),
    ("Blue", [40, 70, 220]),
    ("Black", [25, 25, 25]),
    ("White", [245, 245, 245]),
    ("Grey", [128, 128, 128]),
    ("Yellow", [240, 220, 40]),
    ("Purple", [150, 50, 200]),
    ("Aqua", [40, 210, 210]),
];
const GREY: usize = 5;
const THREAD: u16 = 3318;
const LEASHED: u16 = 3632;
const RIDING: u16 = 3650;

/// Food that players can get, and the number of its color.
#[rustfmt::skip]
const FOODS: [(u16, usize); 22] = [
    (676, 0), (962, 0), (964, 0),
    (540, 1), (LOLLIPOP, 1),
    (196, 2),
    (968, 3), (3474, 3),
    (868, 4), (874, 4), (1474, 4), (1634, 4),
    (950, 5), (3600, 5), (3816, 5),
    (958, 6), (966, 6), (SPIKE_JUICE, 6), (4764, 6), (3836, 6),
    (BUBBLE_GUM, 7),
    (3240, 8),
];
/// It makes them ill.
const GREEN_BEER: u16 = 540;

/// Percent of the way to the color of a meal that one of it goes.
const TINT: i32 = 25;
const THREADS: u64 = 10;
/// One of how many games breaks the toy, and how long a worm dances.
const BREAKS: u64 = 10;
const DANCE: u64 = 3_000;
/// Experience for a harvest.
const SPUN: u64 = 10;
const NAMES: [&str; 12] = [
    "Silky", "Wiggles", "Noodle", "Mulberry", "Squirmy", "Bombyx", "Puff", "Spindle", "Twirl",
    "Loopy", "Satin", "Mochi",
];
const NAME: TextRules = TextRules::line(1, 16);

/// Milliseconds of a day in the life of a worm. Tests make it shorter.
static DAY: OnceLock<u64> = OnceLock::new();
fn day() -> u64 {
    *DAY.get().unwrap_or(&86_400_000)
}
/// Reads the length of a day in seconds. It counts for worms only.
pub(super) fn set_day(seconds: &str) -> ComfortResult<()> {
    let seconds = seconds.parse::<u64>().ok();
    let seconds = seconds.filter(|s| (5..=86_400).contains(s));
    let seconds = seconds
        .ok_or_else(|| ComfortError::config("KELP_QA_WORM_DAY has to be 5 to 86400 seconds"))?;
    let _ = DAY.set(seconds * 1000);
    Ok(())
}
/// Days until it is grown, old, and dead, how long a meal lasts and food at most, and how long
/// it can be ill.
const GROWN: u64 = 2;
const OLD: u64 = 15;
const LIFE: u64 = 20;
const STOCK: u64 = 2;
const ILL: u64 = 2;

/// Whether nobody may place another one there.
pub(super) fn is_full(world: &WorldInstance) -> bool {
    let all = (0..world.height_tiles()).flat_map(|y| (0..world.width_tiles()).map(move |x| (x, y)));
    let tiles = all.filter_map(|(x, y)| world.get_tile(x, y));
    tiles.filter(|t| t.fg_raw == u32::from(WORM)).count() >= MOST
}

fn thread(color: usize) -> u16 {
    THREAD + 2 * color as u16
}
/// Clothes have yellow and purple the other way round.
fn pet(first: u16, color: usize) -> u16 {
    let place = match color {
        6 => 7,
        7 => 6,
        other => other as u16,
    };
    first + 2 * place
}
pub(super) fn threads() -> impl Iterator<Item = u16> {
    (0..COLORS.len()).map(thread)
}
/// Worms that are worn. They come from a leash or a saddle, and the store does not sell them.
pub(super) fn pets() -> impl Iterator<Item = u16> {
    let all = |first| (0..COLORS.len()).map(move |n| pet(first, n));
    all(LEASHED).chain(all(RIDING))
}
/// What players only hold.
pub(super) fn goods() -> impl Iterator<Item = u16> {
    SUPPLIES.iter().map(|s| s.0).chain([LEASH])
}
fn food(raw: u16) -> Option<usize> {
    FOODS.iter().find(|f| f.0 == raw).map(|f| f.1)
}
/// Whether something can be done with it on a worm, other than catching it.
pub(super) fn is_care(raw: u32) -> bool {
    u16::try_from(raw)
        .is_ok_and(|raw| [ANTIDOTE, WATER, GRUEL, SOUL, TOY].contains(&raw) || food(raw).is_some())
}
pub(super) fn catches(raw: u32) -> bool {
    [LEASH, SADDLE].map(u32::from).contains(&raw)
}

/// Times are in milliseconds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Worm {
    name: String,
    born: u64,
    /// Zero before the first harvest.
    harvested: u64,
    food: u64,
    water: u64,
    color: [u8; 3],
    /// Since when it is ill.
    ill: Option<u64>,
    dead: bool,
    /// The next harvest is a full one.
    charged: bool,
    dances: u64,
}

/// What somebody does with a worm. It is applied to what is there by then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Use(u16),
    Harvest,
    Name(String),
}

/// What an act costs and gives, and the worm after it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Step {
    pub next: Worm,
    pub takes: Option<u16>,
    pub gives: Option<(u16, u32)>,
    pub text: String,
}

impl Worm {
    pub fn new(now: u64) -> Self {
        Self {
            name: NAMES[(now % NAMES.len() as u64) as usize].into(),
            born: now,
            harvested: 0,
            food: now + day(),
            water: now + day(),
            color: COLORS[GREY].1,
            ill: None,
            dead: false,
            charged: false,
            dances: 0,
        }
    }
    /// With everything that time did to it.
    pub fn at(&self, now: u64) -> Self {
        let mut next = self.clone();
        if next.dead {
            return next;
        }
        let empty = next.food.min(next.water);
        if next.ill.is_none() && now > empty {
            next.ill = Some(empty);
        }
        let ill = next.ill.is_some_and(|since| now >= since + ILL * day());
        next.dead = ill || self.age(now) >= LIFE * day();
        next
    }
    fn age(&self, now: u64) -> u64 {
        now.saturating_sub(self.born)
    }
    pub fn is_dead(&self, now: u64) -> bool {
        self.at(now).dead
    }
    /// When it has thread, if it stays well.
    fn ready_at(&self) -> u64 {
        (self.born + GROWN * day()).max(match self.harvested {
            0 => 0,
            last => last + day(),
        })
    }
    pub fn ready(&self, now: u64) -> bool {
        let worm = self.at(now);
        !worm.dead && worm.ill.is_none() && now >= worm.ready_at()
    }
    /// The number of the color that is closest to its own.
    fn color(&self) -> usize {
        let off = |color: &[u8; 3]| -> u32 {
            let both = color.iter().zip(self.color);
            both.map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum()
        };
        let all = 0..COLORS.len();
        all.min_by_key(|n| off(&COLORS[*n].1)).unwrap_or(GREY)
    }
    /// The worm to wear that a leash or a saddle makes of it.
    pub fn caught(&self, tool: u32, now: u64) -> ComfortResult<u16> {
        let worm = self.at(now);
        if worm.dead || worm.ill.is_some() || worm.age(now) < GROWN * day() {
            let text = format!("{} needs to be grown and healthy first.", self.name);
            return Err(ComfortError::conflict(text));
        }
        let first = if tool == u32::from(LEASH) {
            LEASHED
        } else {
            RIDING
        };
        Ok(pet(first, worm.color()))
    }

    pub fn after(
        &self,
        act: &Act,
        now: u64,
        mut below: impl FnMut(u64) -> u64,
    ) -> ComfortResult<Step> {
        let mut next = self.at(now);
        let name = next.name.clone();
        let refuse = |why: &str| Err(ComfortError::conflict(format!("{name} {why}")));
        let more = |until: u64| (until.max(now) + day()).min(now + STOCK * day());
        let (mut takes, mut gives) = (None, None);
        let text = match act {
            Act::Name(new) => {
                let new = new.trim();
                if new.is_empty() || !new.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ') {
                    let text = "Names have only letters, digits and spaces.";
                    return Err(ComfortError::conflict(text));
                }
                next.name = new.chars().take(NAME.max.into()).collect();
                format!("Your silkworm is called {} now.", next.name)
            }
            Act::Use(SOUL) if next.dead => {
                // It goes on as a grown one.
                next = Self {
                    name: name.clone(),
                    color: next.color,
                    born: now.saturating_sub(GROWN * day()),
                    harvested: now,
                    ..Self::new(now)
                };
                takes = Some(SOUL);
                format!("{name} lives again!")
            }
            _ if next.dead => return refuse("is dead. A Silkworm Soul could bring it back."),
            Act::Harvest => {
                if !next.ready(now) {
                    return refuse("has no thread yet.");
                }
                let count = match next.charged {
                    true => THREADS,
                    false => 1 + below(THREADS),
                };
                (next.harvested, next.charged) = (now, false);
                let thread = thread(next.color());
                gives = Some((thread, count as u32));
                format!("{name} made {count} {}!", named(thread))
            }
            Act::Use(SOUL) => return refuse("is still alive."),
            Act::Use(TOY) => {
                next.dances = now + DANCE;
                if below(BREAKS) == 0 {
                    takes = Some(TOY);
                    format!("{name} broke the toy!")
                } else {
                    format!("{name} dances happily!")
                }
            }
            Act::Use(ANTIDOTE) => {
                if next.ill.is_none() {
                    return refuse("isn't sick.");
                }
                // Or it would be ill again at once.
                if next.food <= now {
                    return refuse("is starving. Feed it before you cure it.");
                }
                if next.water <= now {
                    return refuse("is thirsty. Give it water before you cure it.");
                }
                next.ill = None;
                takes = Some(ANTIDOTE);
                format!("{name} feels better!")
            }
            Act::Use(WATER) => {
                next.water = more(next.water);
                takes = Some(WATER);
                format!("{name} drinks the water.")
            }
            Act::Use(raw) => {
                let color = food(*raw);
                if color.is_none() && *raw != GRUEL {
                    return refuse("doesn't eat that.");
                }
                next.food = more(next.food);
                takes = Some(*raw);
                if let Some(color) = color {
                    for (is, wanted) in next.color.iter_mut().zip(COLORS[color].1) {
                        let (a, b) = (i32::from(*is), i32::from(wanted));
                        *is = (a + (b - a) * TINT / 100) as u8;
                    }
                }
                next.charged |= *raw == SPIKE_JUICE;
                if *raw == GREEN_BEER && next.ill.is_none() {
                    next.ill = Some(now);
                    format!("{name} doesn't look so good...")
                } else {
                    format!("{name} eats the {}.", named(*raw))
                }
            }
        };
        Ok(Step {
            next,
            takes,
            gives,
            text,
        })
    }

    /// The bytes that clients read behind the tile. They count on by themselves.
    pub fn bytes(&self, now: u64) -> Vec<u8> {
        let worm = self.at(now);
        let seconds = |ms: u64| u32::try_from(ms / 1000).unwrap_or(i32::MAX as u32);
        let mut out = vec![31, u8::from(worm.dead)];
        out.extend((worm.name.len() as u16).to_le_bytes());
        out.extend(worm.name.as_bytes());
        out.extend(seconds(worm.age(now)).to_le_bytes());
        let last = worm.harvested.max(worm.born);
        out.extend(seconds(now.saturating_sub(last)).to_le_bytes());
        // Seconds of what it does, and the number of a dance.
        let dances = !worm.dead && now < worm.dances;
        out.extend((if dances { DANCE as u32 / 1000 } else { 0 }).to_le_bytes());
        out.push(if dances { 2 } else { 0 });
        for until in [worm.food, worm.water] {
            out.extend(seconds(until.saturating_sub(now)).to_le_bytes());
        }
        out.push(u8::MAX);
        out.extend(worm.color);
        let ill = worm
            .ill
            .map_or(0, |since| seconds(now.saturating_sub(since)).max(1));
        out.extend(ill.to_le_bytes());
        out
    }
}

fn named(raw: u16) -> String {
    let name = blocks::name(raw.into());
    name.unwrap_or("something".into()).into()
}

fn page(worm: &Worm, manages: bool, now: u64) -> ComfortResult<Dialog> {
    let worm = worm.at(now);
    let mut new = card("card.worm", &worm.name, WORM.into())?;
    let left = |until: u64| match until.saturating_sub(now) {
        0 => "none left".to_owned(),
        ms => format!("for {}", duration(ms)),
    };
    let age = worm.age(now);
    let stage = match age / day() {
        0..GROWN => "young",
        GROWN..OLD => "grown",
        _ => "old",
    };
    new = match (worm.dead, worm.ill) {
        (true, _) => new.text("It is dead. A Silkworm Soul brings it back."),
        (_, Some(since)) => {
            let ends = (since + ILL * day()).saturating_sub(now);
            new.text(format!(
                "It is ill, and dies in {}. Feed it, give it water, then use an Antidote.",
                duration(ends)
            ))
        }
        _ if worm.ready(now) => new.text("It has thread for you. Punch it!"),
        _ => new.text(format!(
            "It has thread in {}.",
            duration(worm.ready_at().saturating_sub(now))
        )),
    };
    if !worm.dead {
        new = new
            .text(format!("Age: {}, {stage}", duration(age)))
            .text(format!("Food: {}", left(worm.food)))
            .text(format!("Water: {}", left(worm.water)));
        if worm.charged {
            new = new.text(format!("The next harvest gives {THREADS} threads."));
        }
    }
    let color = worm.color();
    new = new.entry(
        item(thread(color).into())?,
        format!("Its thread is {}", COLORS[color].0),
    );
    if manages && !worm.dead {
        let name = Input::text("name", "Name", NAME).with_text(worm.name.clone());
        new = new
            .field(name)
            .push_button(Button::new("write", "Rename", ButtonKind::Submit).tone(Tone::Primary));
    }
    new = new
        .spacer()
        .header("Food")
        .text("Each meal changes its color a little. Gruel does not.");
    for (n, (name, _)) in COLORS.iter().enumerate() {
        let known = |f: &&(u16, usize)| f.1 == n && blocks::exists(f.0.into());
        let foods: Vec<_> = FOODS.iter().filter(known).map(|f| named(f.0)).collect();
        if !foods.is_empty() {
            new = new.text(format!("{name}: {}", foods.join(", ")));
        }
    }
    new.close_button("Close").build()
}

impl Connections {
    pub(super) fn show_worm(&mut self, slot: usize, place: Sign, worm: &Worm, manages: bool) {
        let page = page(worm, manages, ledger::now_ms());
        self.show_card(slot, page, View::Worm(place));
    }
    pub(super) async fn answer_worm(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        place: Sign,
        values: &Values,
    ) -> ComfortResult<()> {
        let name = values.text("name")?.to_owned();
        self.tend(state, slot, account, place, Act::Name(name))
            .await
    }

    pub(super) async fn tend(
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
        let now = ledger::now_ms();
        let farm = &mut self.farm;
        let done = self
            .ledger
            .tend_later(account, &place.world, place.place, (&act, now), |n| {
                farm.below(n)
            })
            .await?;
        self.sync(state, account).await?;
        let (x, y) = place.place;
        let there = signs::attachment(place.raw, &Words::Worm(done.step.next));
        let tile = tools::Change::Tile {
            world: place.world,
            place: place.place,
            frame: tools::tile_frame(x, y, done.cell, Some(&there)),
            experience: if act == Act::Harvest { SPUN } else { 0 },
            seen: Vec::new(),
        };
        let changes = [tile, tools::Change::Answer(done.step.text)];
        self.unconfirmed
            .extend(changes.map(|change| tools::Unconfirmed {
                ticket: done.ticket,
                account,
                change,
            }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_800_000_000_000;
    const D: u64 = 86_400_000;

    fn with(worm: &Worm, raw: u16, now: u64) -> Worm {
        worm.after(&Act::Use(raw), now, |_| 5).unwrap().next
    }
    /// Fed and watered every day until then.
    fn kept(days: u64) -> Worm {
        (0..days).fold(Worm::new(T), |worm, n| {
            with(&with(&worm, GRUEL, T + n * D), WATER, T + n * D)
        })
    }

    #[test]
    fn a_worm_that_is_cared_for_gives_thread_every_day() {
        let worm = kept(2);
        assert!(!worm.ready(T + 2 * D - 1) && worm.ready(T + 2 * D));
        let step = worm.after(&Act::Harvest, T + 2 * D, |_| 5).unwrap();
        assert_eq!(step.gives, Some((3328, 6)));
        assert!(step
            .next
            .after(&Act::Harvest, T + 2 * D + 1, |_| 5)
            .is_err());
        let worm = with(&with(&step.next, SPIKE_JUICE, T + 2 * D), WATER, T + 2 * D);
        let step = worm.after(&Act::Harvest, T + 3 * D, |_| 0).unwrap();
        assert_eq!(step.gives.unwrap().1, 10);
        assert!(!step.next.charged);
    }

    #[test]
    fn hunger_makes_it_ill_and_a_cure_needs_food_and_water() {
        let worm = Worm::new(T);
        assert!(worm.at(T + D).ill.is_none() && worm.at(T + D + 1).ill == Some(T + D));
        let now = T + 2 * D;
        let cure = |worm: &Worm| worm.after(&Act::Use(ANTIDOTE), now, |_| 5);
        assert!(cure(&worm).is_err());
        let worm = with(&worm, GRUEL, now);
        assert!(cure(&worm).is_err());
        let worm = with(&worm, WATER, now);
        assert!(!worm.ready(now) && worm.ill.is_some());
        let step = cure(&worm).unwrap();
        assert_eq!(step.takes, Some(ANTIDOTE));
        assert!(step.next.at(now + 1).ill.is_none());
        // Without a cure it dies, although it has food.
        assert!(worm.is_dead(T + 3 * D));
    }

    #[test]
    fn it_dies_of_age_and_a_soul_brings_it_back_grown() {
        let worm = kept(20);
        assert!(!worm.is_dead(T + 20 * D - 1) && worm.is_dead(T + 20 * D));
        let now = T + 30 * D;
        assert!(worm.after(&Act::Use(WATER), now, |_| 5).is_err());
        assert!(kept(1).after(&Act::Use(SOUL), T, |_| 5).is_err());
        let back = with(&worm, SOUL, now);
        assert!(!back.is_dead(now) && !back.ready(now) && back.ready(now + D));
        assert_eq!(back.name, worm.name);
    }

    #[test]
    fn food_changes_the_color_and_the_worm_that_is_caught() {
        let mut worm = kept(2);
        let now = T + 2 * D;
        assert_eq!(worm.caught(LEASH.into(), now).unwrap(), 3642);
        for _ in 0..8 {
            worm = with(&worm, BUBBLE_GUM, now);
        }
        assert_eq!(COLORS[worm.color()].0, "Purple");
        assert_eq!(worm.caught(LEASH.into(), now).unwrap(), 3644);
        assert_eq!(worm.caught(SADDLE.into(), now).unwrap(), 3662);
        assert!(worm.food <= now + 2 * D);
        assert!(Worm::new(T).caught(LEASH.into(), T + D).is_err());
        assert!(with(&worm, GREEN_BEER, now)
            .caught(LEASH.into(), now)
            .is_err());
    }

    #[tokio::test]
    async fn a_world_has_room_for_forty() -> ComfortResult<()> {
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let id = WorldId::parse("KELP")?;
        let world = engine.state_mut().try_ensure_world(id)?;
        let cell = TileCell {
            fg_raw: WORM.into(),
            ..TileCell::AIR
        };
        for n in 0..MOST as u32 {
            assert!(!is_full(world), "{n}");
            world.set_tile(n % world.width_tiles(), n / world.width_tiles(), cell)?;
        }
        assert!(is_full(world));
        world.set_tile(0, 0, TileCell::AIR)?;
        assert!(!is_full(world));
        Ok(())
    }

    #[test]
    fn a_name_is_plain_and_the_toy_can_break() {
        let worm = Worm::new(T);
        let call = |name: &str| worm.after(&Act::Name(name.into()), T, |_| 5);
        assert_eq!(call(" Anna 2 ").unwrap().next.name, "Anna 2");
        assert!(call("  ").is_err() && call("`4Red|x").is_err());
        let play = |n| worm.after(&Act::Use(TOY), T, move |_| n).unwrap().takes;
        assert_eq!((play(0), play(1)), (Some(TOY), None));
    }

    #[test]
    fn clients_read_all_of_its_bytes() {
        let mut worm = Worm::new(T);
        worm.name = "Abc".into();
        let bytes = worm.bytes(T + 10_000);
        assert_eq!((bytes.len(), &bytes[..7]), (36, &b"\x1f\0\x03\0Abc"[..]));
        assert_eq!(bytes[7..11], 10u32.to_le_bytes());
        assert_eq!(bytes[20..24], 86_390u32.to_le_bytes());
        assert_eq!(bytes[28..36], [255, 128, 128, 128, 0, 0, 0, 0]);
        let dances = with(&worm, TOY, T).bytes(T + 1);
        assert_eq!(dances[15..20], [3, 0, 0, 0, 2]);
        let words = Words::Worm(worm);
        assert_eq!(Words::read(&words.detail()), Some(words));
    }

    #[test]
    fn every_color_has_food_and_everything_has_its_own_number() {
        for n in 0..COLORS.len() {
            assert!(FOODS.iter().any(|f| f.1 == n && f.0 != GREEN_BEER));
        }
        let all: std::collections::BTreeSet<_> = pets().chain(threads()).collect();
        assert_eq!(all.len(), 27);
        assert_eq!((all.first(), all.last()), (Some(&3318), Some(&3666)));
        assert!(set_day("4").is_err() && set_day("x").is_err());
    }
}
