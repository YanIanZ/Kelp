//! Fishing. A line is in the water of a tile while its player sits still. It is only in memory:
//! what counts is the bait that leaves the bag and the catch that comes into it. The server
//! decides when something bites and what it is, before the player reels it in.
use super::menus::{Place, Sheet, Step};
use super::*;
use crate::dialogs::Tone;
use crate::logon;
use crate::text::{RichText, TextColor};

/// Rods that the store has besides the ordinary one, and what else helps.
pub(super) const GEAR: [(u16, u16); 4] = [(LICORICE, 400), (EASY, 600), (GOLDEN, 1200), (HAT, 150)];
const ROD: u16 = 2912;
/// Bites more often.
const LICORICE: u16 = 3010;
/// Leaves twice as much time to reel in.
const EASY: u16 = 3008;
/// Catches heavier fish.
const GOLDEN: u16 = 3040;
/// Saves a bait now and then.
const HAT: u16 = 3042;

/// The heaviest of each fish in pounds, and pounds for one gem.
#[rustfmt::skip]
const FISH: [(u16, u32, u32); 35] = [
    (3000, 15, 15), (3024, 200, 6), (3026, 30, 15), (3030, 50, 15), (3032, 90, 15), (3034, 120, 15),
    (3036, 160, 15), (3038, 70, 15), (3092, 200, 12), (3094, 200, 12), (3096, 200, 12),
    (3220, 200, 6), (3222, 120, 15), (3224, 150, 15), (3226, 180, 15), (3434, 150, 15),
    (3436, 150, 15), (3438, 150, 15), (3440, 150, 15), (3544, 150, 15), (3550, 150, 15),
    (3620, 150, 15), (3746, 150, 15), (3814, 160, 6), (3820, 150, 15), (4958, 200, 6),
    (5100, 150, 15), (5448, 200, 6), (5450, 50, 15), (5538, 160, 15), (5542, 60, 15),
    (5548, 60, 15), (5552, 120, 15), (5574, 190, 6), (5580, 190, 6),
];
/// Two more that need no table of their own.
const RARE: [(u16, u32, u32); 2] = [(7744, 200, 6), (10264, 150, 15)];

/// Each bait and what bites on it. What is there twice is twice as likely.
#[rustfmt::skip]
const BAITS: [(u16, &[u16]); 11] = [
    (2914, &[846, 8964, 3000, 3000, 3034, 3034, 3038, 3038, 3028, 3012, 344]),
    (3012, &[3000, 3000, 3030, 3030, 3038, 3038, 3036, 3036, 846, 444, 8966, 3028, 3022, 3014, 11166]),
    (3014, &[3030, 3030, 3026, 3026, 3038, 3038, 3000, 3000, 3032, 3032, 444, 8966, 8964, 1520, 1542, 3016, 10786]),
    (3016, &[846, 3026, 3026, 3038, 3038, 3032, 3032, 3036, 3036, 444, 1522, 8256, 8964, 1542, 3018, 10786, 10566, 12448]),
    (3018, &[846, 3036, 3036, 3036, 3036, 3034, 3034, 3034, 3034, 3032, 3032, 3032, 3032, 3024, 3024, 4958, 1520, 8966, 1522, 3022, 3008, 3020, 3812, 5612, 12448]),
    (3020, &[1542, 3022, 1520, 1522, 3028, 3038, 3038, 3026, 3026, 3030, 3030, 3036, 3036, 7744, 3032, 3032, 3000, 3000, 3034, 3034, 4958, 3024, 3814]),
    (3098, &[3096, 3096, 3094, 3094, 3092, 3092, 1200, 1202, 1198]),
    (3218, &[3222, 3224, 5450, 5448, 3220, 3226, 3020]),
    (3432, &[3544, 3820, 3434, 3438, 3436, 3440, 3550, 3620, 3746, 10264, 5100]),
    (5526, &[8254, 5542, 5538, 5620, 5622, 5612, 5526, 5580, 3020, 11734]),
    (5528, &[5574, 8968, 5552, 5548, 5618, 5614, 8252, 11052, 5616, 5528, 3020]),
];
/// What the store sells of them, and for how many gems a pack. The others are only caught.
pub(super) const SHELF: [(u16, u16); 6] = [
    (2914, 5),
    (3098, 60),
    (3218, 60),
    (3432, 75),
    (5526, 75),
    (5528, 75),
];

/// Things from the water that are worn or placed, and that nobody sells.
#[rustfmt::skip]
const TREASURES: [u16; 21] = [
    3022, 3028, 3812, 5612, 5614, 5616, 5618, 5620, 5622, 8252, 8254, 8256, 8964, 8966, 8968,
    10566, 10786, 11052, 11166, 11734, 12448,
];

pub(super) fn made() -> impl Iterator<Item = u16> {
    TREASURES.into_iter().chain(GEAR.iter().map(|g| g.0))
}
pub(super) fn goods() -> impl Iterator<Item = u16> {
    let fish = FISH.iter().chain(&RARE).map(|f| f.0);
    fish.chain(BAITS.iter().map(|b| b.0))
}
pub(super) fn is_bait(raw: u32) -> bool {
    BAITS.iter().any(|b| u32::from(b.0) == raw)
}
fn fish(raw: u16) -> Option<(u32, u32)> {
    let found = FISH.iter().chain(&RARE).find(|f| f.0 == raw)?;
    Some((found.1, found.2))
}
/// Gems for this many pounds of a fish.
fn worth(raw: u16, pounds: u32) -> u32 {
    fish(raw).map_or(0, |(_, each)| pounds / each)
}

/// Milliseconds between two chances for a bite, and to reel it in. The way to a player and back
/// is part of the second.
const BEAT: u64 = 1000;
const WINDOW: u64 = 2500;

/// Percent of the beats in which something bites.
fn chance(rod: u16) -> u64 {
    if rod == LICORICE {
        50
    } else {
        30
    }
}
fn is_rod(raw: u16) -> bool {
    [ROD, LICORICE, EASY, GOLDEN].contains(&raw)
}

/// What bites on a bait, and how many of it. A fish counts in pounds.
fn bite(bait: u16, rod: u16, mut below: impl FnMut(u64) -> u64) -> Option<(u16, u32)> {
    let all = BAITS.iter().find(|b| b.0 == bait)?.1;
    // An item file may lack some of them.
    let known: Vec<_> = all
        .iter()
        .filter(|r| blocks::exists((**r).into()))
        .collect();
    let raw = **known.get(below(known.len().max(1) as u64) as usize)?;
    let count = fish(raw).map_or(1, |(most, _)| {
        let pounds = 1 + below(most.into()) as u32;
        match rod == GOLDEN {
            true => (pounds + pounds / 4).min(most),
            false => pounds,
        }
    });
    Some((raw, count))
}

/// A line in the water.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Line {
    world: WorldId,
    place: (u32, u32),
    /// Where the player sits.
    from: (f32, f32),
    bait: u16,
    rod: u16,
    next: u64,
    /// What bites, and until when it can be reeled in.
    bite: Option<(u16, u32, u64)>,
}
impl Line {
    /// Whether something bites now. The last one that nobody reeled in is gone first.
    fn beat(&mut self, now: u64, mut below: impl FnMut(u64) -> u64) -> bool {
        if now < self.next {
            return false;
        }
        self.next = now + BEAT;
        match self.bite {
            Some((_, _, until)) if until >= now => false,
            Some(_) => {
                self.bite = None;
                false
            }
            None if below(100) >= chance(self.rod) => false,
            None => {
                let window = if self.rod == EASY { 2 * WINDOW } else { WINDOW };
                let what = bite(self.bait, self.rod, below);
                self.bite = what.map(|(raw, count)| (raw, count, now + window));
                self.bite.is_some()
            }
        }
    }
    fn caught(&self, now: u64) -> Option<(u16, u32)> {
        let bite = self.bite.filter(|b| b.2 >= now);
        bite.map(|(raw, count, _)| (raw, count))
    }
    pub fn frame(&self, player: PlayerId) -> Vec<u8> {
        frame(player, self.place, true)
    }
}

/// Draws a line, or takes it out of the water.
fn frame(player: PlayerId, (x, y): (u32, u32), out: bool) -> Vec<u8> {
    let mut line = vec![0u8; 61];
    (line[0], line[4], line[7]) = (4, 31, if out { 0 } else { 2 });
    line[8..10].copy_from_slice(&(player.get() as u16).to_le_bytes());
    line[48..50].copy_from_slice(&(x as u16).to_le_bytes());
    line[52..54].copy_from_slice(&(y as u16).to_le_bytes());
    line
}

/// One or two tiles beside the player, and not above.
fn within((px, py): (f32, f32), (x, y): (u32, u32)) -> bool {
    let (dx, dy) = (x as i64 - px as i64, y as i64 - py as i64);
    (1..=2).contains(&dx.abs()) && (0..=2).contains(&dy)
}

/// All fish of a bag, by number and pounds.
fn basket(bag: &[(u16, u16)]) -> Vec<(u16, u32)> {
    let fish = bag.iter().filter(|b| fish(b.0).is_some());
    fish.map(|(raw, n)| (*raw, u32::from(*n))).collect()
}

fn market(basket: &[(u16, u32)], told: Option<String>) -> ComfortResult<Sheet> {
    let all: u32 = basket.iter().map(|(raw, n)| worth(*raw, *n)).sum();
    let mut s = Sheet::new("fish", "Fish market", 3000)?
        .when(told.is_some(), |s| {
            let told = told.unwrap_or_default();
            s.text(RichText::default().colored(told, TextColor::Green))
        })
        .text("Every fish is paid by its weight. Rare ones are worth more.")
        .when(basket.is_empty(), |s| {
            s.text("You have no fish. Wear a Fishing Rod, sit beside water and use a Wiggly Worm on it.")
        });
    for (raw, pounds) in basket {
        let name = blocks::name((*raw).into()).unwrap_or_default();
        let line = RichText::new(format!("{pounds} lb. {name}  "));
        let line = line.colored(format!("{} gems", worth(*raw, *pounds)), TextColor::Yellow);
        let item = ItemId::new((*raw).into());
        let item = item.ok_or_else(|| ComfortError::internal("item of a page"))?;
        s = s.with(|d| d.entry(item, line));
    }
    let label = format!("Sell all for {all} gems");
    let s = s.space().when(all > 0, |s| {
        s.button("sell", &label, Tone::Primary, Step::Go(Place::Fish(true)))
    });
    Ok(s.back(Place::Home))
}

impl Connections {
    pub(super) fn line_of(&self, slot: usize) -> Option<&Line> {
        self.hub.lines.get(&self.writers[slot]?)
    }

    /// Where a player sits, if that is in the world of the line.
    fn sits(&self, state: &EngineState, slot: usize) -> Option<(PlayerId, WorldId, (f32, f32))> {
        let (player, world) = self.here(state, slot)?;
        let body = state.players.get(&player)?.body;
        let middle = (body.x + body.width / 2., body.y + body.height / 2.);
        Some((player, world, middle))
    }

    /// Puts a bait into the water of a tile.
    pub(super) async fn cast(
        &mut self,
        state: &mut EngineState,
        slot: usize,
        account: AccountId,
        bait: u16,
        place: (u32, u32),
    ) -> ComfortResult<()> {
        let refuse = |why: &str| Err(ComfortError::conflict(why));
        if self.deal_of(account).is_some() {
            return refuse("Finish your trade first.");
        }
        let missing = || ComfortError::not_found("player");
        let (player, world, from) = self.sits(state, slot).ok_or_else(missing)?;
        let tile = state.worlds.get(&world);
        let tile = tile
            .and_then(|w| w.get_tile(place.0, place.1))
            .ok_or_else(missing)?;
        if !decor::is_wet(tile.flags) {
            return refuse("There's no water here. Use a Water Bucket first.");
        }
        if tile.fg_raw != 0 {
            return refuse("Something is blocking the way!");
        }
        let outfit = self.worn[slot];
        let Some(rod) = outfit.iter().copied().find(|raw| is_rod(*raw)) else {
            return refuse("You'll need a fishing rod to fish!");
        };
        if !within(from, place) {
            return refuse("Sit still beside the water before you try to fish!");
        }
        let now = ledger::now_ms();
        let line = Line {
            world: world.clone(),
            place,
            from,
            bait,
            rod,
            next: now + BEAT,
            bite: None,
        };
        let packet = line.frame(player);
        if outfit.contains(&HAT) && self.farm.below(100) < 5 {
            self.show(state, &world, &packet);
        } else {
            let ticket = self.ledger.trash_later(account, (bait.into(), 1)).await?;
            self.sync(state, account).await?;
            for change in [
                tools::Change::Bag(String::new()),
                tools::Change::Frame {
                    world,
                    frame: packet,
                },
            ] {
                self.unconfirmed.push(tools::Unconfirmed {
                    ticket,
                    account,
                    change,
                });
            }
        }
        self.hub.lines.insert(account, line);
        Ok(())
    }

    /// Takes the line of a player out of the water. Nothing is caught.
    fn unwind(&mut self, state: &EngineState, account: AccountId, why: &str) {
        let Some(line) = self.hub.lines.remove(&account) else {
            return;
        };
        let here = self.slot_of(account).and_then(|i| self.here(state, i));
        if let Some((player, world)) = here.filter(|(_, w)| *w == line.world) {
            self.show(state, &world, &frame(player, line.place, false));
            if let Some(i) = self.slot_of(account) {
                self.hub.push(1 << i, logon::overlay(why));
            }
        }
    }

    /// Reels in. What bites goes into the bag.
    pub(super) async fn reel(
        &mut self,
        state: &mut EngineState,
        account: AccountId,
    ) -> ComfortResult<()> {
        let caught = self.hub.lines.get(&account);
        let caught = caught.and_then(|l| l.caught(ledger::now_ms()));
        let Some((raw, count)) = caught else {
            self.unwind(state, account, "There was nothing on the line!");
            return Ok(());
        };
        let given = self.ledger.catch_later(account, (raw, count)).await;
        let (ticket, count) = match given {
            Ok(given) => given,
            Err(e) if e.kind() == ErrorKind::LimitExceeded => {
                self.unwind(state, account, e.message());
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let line = self.hub.lines.remove(&account);
        self.sync(state, account).await?;
        let name = blocks::name(raw.into()).unwrap_or("something".into());
        let (text, experience) = match fish(raw) {
            Some(_) => (
                format!("You caught a {count} lb. {name}!"),
                1 + u64::from(count) / 20,
            ),
            None => (format!("You caught a {name}!"), 5),
        };
        let mut changes = vec![tools::Change::Bag(text.clone())];
        let slot = self.slot_of(account);
        if let Some((line, (player, world))) = line.zip(slot.and_then(|i| self.here(state, i))) {
            let at = (line.place.0 as f32 + 0.5, line.place.1 as f32 + 0.5);
            for frame in [
                frame(player, line.place, false),
                effects::thrown(raw, player, player, at),
                logon::bubble(player.get() as i32, &text),
            ] {
                let world = world.clone();
                changes.push(tools::Change::Frame { world, frame });
            }
        }
        if let Some((_, world)) = slot.and_then(|i| self.here(state, i)) {
            let deed = missions::Deed::Caught(raw.into());
            changes.push(tools::Change::Deed(world, deed));
        }
        for change in changes {
            self.unconfirmed.push(tools::Unconfirmed {
                ticket,
                account,
                change,
            });
        }
        self.learn(state, account, experience);
        Ok(())
    }

    /// Lets something bite, and ends the lines of those who moved.
    pub(super) fn fishing_step(&mut self, state: &EngineState, now: u64) {
        let all: Vec<_> = self.hub.lines.keys().copied().collect();
        for account in all {
            let slot = self.slot_of(account);
            let sits = slot.and_then(|i| Some((i, self.sits(state, i)?)));
            let line = self.hub.lines.get(&account).cloned();
            let (Some((slot, (player, world, at))), Some(mut line)) = (sits, line) else {
                self.hub.lines.remove(&account);
                continue;
            };
            let moved = (at.0 - line.from.0).hypot(at.1 - line.from.1) > 0.2;
            if world != line.world {
                self.hub.lines.remove(&account);
            } else if moved || !self.worn[slot].contains(&line.rod) {
                self.unwind(state, account, "Sit still if you wanna fish!");
            } else {
                let bites = line.beat(now, |n| self.farm.below(n));
                if bites {
                    let (x, y) = (line.place.0 as f32 + 0.5, line.place.1 as f32 + 0.5);
                    self.show(state, &world, &logon::particle(34, x, y));
                    let splash = logon::sound(player.get() as i32, "audio/splash.wav");
                    self.show(state, &world, &splash);
                }
                self.hub.lines.insert(account, line);
            }
        }
    }

    /// The page of the market, after selling if that was asked for.
    pub(super) async fn sell_fish(
        &mut self,
        state: &mut EngineState,
        account: AccountId,
        sells: bool,
    ) -> ComfortResult<Sheet> {
        let (bag, _, _) = self.ledger.bag(account).await?;
        let fish = basket(&bag);
        if !sells || fish.is_empty() {
            return market(&fish, None);
        }
        if self.deal_of(account).is_some() {
            return Err(ComfortError::conflict("Finish your trade first."));
        }
        // What is too light for a gem stays.
        let sold: Vec<_> = fish.into_iter().filter(|f| worth(f.0, f.1) > 0).collect();
        let gems = sold.iter().map(|(raw, n)| worth(*raw, *n)).sum();
        let (ticket, purse) = self.ledger.sell_later(account, &sold, gems).await?;
        self.sync(state, account).await?;
        let told = format!("You sold your fish for {gems} gems.");
        for change in [
            tools::Change::Bag(told.clone()),
            tools::Change::Purse(purse),
        ] {
            self.unconfirmed.push(tools::Unconfirmed {
                ticket,
                account,
                change,
            });
        }
        let (bag, _, _) = self.ledger.bag(account).await?;
        market(&basket(&bag), Some(told))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_know_everything_that_bites() {
        assert!(FISH.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(BAITS.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(SHELF.iter().all(|s| is_bait(s.0.into())));
        for (raw, most, each) in FISH.iter().chain(&RARE) {
            // A pile holds the heaviest one.
            assert!(*most <= ledger::CAPACITY && *each > 0, "{raw}");
        }
        // Whatever is no fish, no bait and no treasure has to be an ordinary item.
        let ordinary = [344, 444, 846, 1198, 1200, 1202, 1520, 1522, 1542];
        for raw in BAITS.iter().flat_map(|b| b.1) {
            let known = goods().chain(made()).chain(ordinary).any(|r| r == *raw);
            assert!(known, "{raw}");
        }
    }

    #[test]
    fn no_bait_of_the_store_pays_for_itself() {
        for (bait, price) in SHELF {
            let catches = BAITS.iter().find(|b| b.0 == bait).unwrap().1;
            // Ten times the gems of an average catch.
            let mean = |raw: &u16| fish(*raw).map_or(0, |(most, each)| 5 * (most + 1) / each);
            let gems = catches.iter().map(mean).sum::<u32>() / catches.len() as u32;
            // Five in a pack. The worm may pay a little, because it takes time.
            let cost = u32::from(price) * 2;
            assert!(gems <= cost + 20, "{bait}: {gems} for {cost}");
        }
    }

    fn line(rod: u16) -> Line {
        Line {
            world: WorldId::parse("LAKE").unwrap(),
            place: (5, 6),
            from: (4., 5.),
            bait: 2914,
            rod,
            next: 1000,
            bite: None,
        }
    }

    #[test]
    fn a_bite_waits_for_a_moment_and_is_gone() {
        let mut l = line(ROD);
        assert!(!l.beat(999, |_| 0), "too early");
        assert!(!l.beat(1000, |_| 30), "no luck");
        // Only dirt is known without an item file, so nothing can bite.
        assert!(!l.beat(2000, |_| 0));
        l.bite = Some((3000, 7, 5000));
        assert_eq!((l.caught(5000), l.caught(5001)), (Some((3000, 7)), None));
        // While it waits nothing else bites, and afterwards the line is empty again.
        assert!(!l.beat(4000, |_| 0) && l.bite.is_some());
        assert!(!l.beat(6000, |_| 0) && l.bite.is_none());
        assert_eq!((chance(ROD), chance(LICORICE)), (30, 50));
    }

    #[test]
    fn water_has_to_be_beside_the_player() {
        let from = (4.5, 5.5);
        for place in [(5, 6), (3, 6), (6, 5), (2, 7)] {
            assert!(within(from, place), "{place:?}");
        }
        for place in [(4, 6), (5, 4), (7, 6), (5, 8)] {
            assert!(!within(from, place), "{place:?}");
        }
    }

    #[test]
    fn fish_are_paid_by_weight() {
        assert_eq!(
            (worth(3038, 70), worth(3024, 200), worth(3000, 14)),
            (4, 33, 0)
        );
        assert_eq!(worth(2, 200), 0);
        let bag = [(2, 9), (3038, 45), (3014, 3)];
        assert_eq!(basket(&bag), [(3038, 45)]);
        let page = market(&basket(&bag), None).unwrap().finish().unwrap().0;
        assert!(page.buttons().any(|b| b.action == "sell"));
        let page = market(&[], None).unwrap().finish().unwrap().0;
        assert!(!page.buttons().any(|b| b.action == "sell"));
    }
}
