//! Steam: machines that set off other machines. Somebody jumps on a stomper or runs through a
//! revolver, and what comes out goes from block to block until it finds no way on.
//!
//! One burst is worked out at once and stored as one change, so nothing waits in a queue that a
//! broken block or a stopped server could leave behind. What lasts for some seconds, such as the
//! light of a lamp, is stored with the time it ends and needs no second change.
use super::ledger::steam::Lit;
use super::tools::{tile_frame, Change, Unconfirmed};
use super::*;
use comfort::prelude::Aabb2D;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) type Spot = (u32, u32);

/// Blocks that one stream passes at most.
const REACH: usize = 49;
/// Blocks that all streams of one burst pass together. Collectors make several of one.
pub(super) const WORK: usize = 256;
/// Bursts in one step of the simulation, in all worlds together. More are left out.
const BURSTS: usize = 8;
/// Milliseconds before the same block gives steam again.
const REST: u64 = 300;
/// Milliseconds a collector keeps what it has.
const KEEPS: u64 = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Dir {
    Up,
    Right,
    Down,
    Left,
}
use Dir::*;

impl Dir {
    const ALL: [Self; 4] = [Up, Right, Down, Left];
    fn turned(self, quarters: usize) -> Self {
        Self::ALL[(self as usize + quarters) % 4]
    }
    fn back(self) -> Self {
        self.turned(2)
    }
    fn upright(self) -> bool {
        matches!(self, Up | Down)
    }
    fn from(self, (x, y): Spot) -> Option<Spot> {
        Some(match self {
            Up => (x, y.checked_sub(1)?),
            Right => (x + 1, y),
            Down => (x, y + 1),
            Left => (x.checked_sub(1)?, y),
        })
    }
}

/// What a block does with steam.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Role {
    /// Straight on, or else to the right, or else to the left.
    #[default]
    Tube,
    /// The same, but players walk past it.
    Pipe,
    /// The same, and it burns whoever touches it for some seconds.
    Vent,
    /// The same, and it throws players up for some seconds.
    Launcher,
    /// Lets steam through from side to side only.
    Level,
    /// Lets steam through up and down only.
    Upright,
    /// One of the two. A punch turns it.
    Crank,
    /// Two ways that do not meet.
    Crossover,
    /// Three ways in, and one out to the side it looks to.
    Funnel,
    FunnelUp,
    FunnelDown,
    /// What comes from above or below leaves to one side, and the next to the other.
    Valve,
    /// Any way on, by chance.
    Scrambler,
    /// Waits until it has enough for every way on.
    Collector,
    /// Steam from below lights it for some seconds.
    Lamp,
    /// Steam from below moves them up or down.
    Spikes,
    /// Steam opens and closes it, and so does a punch.
    Door,
    /// Gives steam downwards when somebody lands on it.
    Stomper,
    /// Gives steam upwards when somebody runs through it.
    Revolver,
}
use self::Role::*;

/// Item, name, and how the item file describes it: action and collision.
type Known = (u16, &'static str, (u8, u8), Role);
#[rustfmt::skip]
const KNOWN: [Known; 22] = [
    (3258, "Steam Gear", (69, 1), Tube),
    (3260, "Steam Tubes", (69, 1), Tube),
    (3262, "Steam Piston", (69, 1), Level),
    (3264, "Steam Lifter Piston", (69, 1), Upright),
    (3266, "Steam Bellows", (69, 1), Level),
    (3268, "Steam Riser Bellows", (69, 1), Upright),
    (3270, "Steam Stomper", (17, 0), Stomper),
    (3280, "Steam Valve", (69, 1), Valve),
    (3284, "Steam Vent", (70, 0), Vent),
    (3286, "Steam Door", (31, 4), Door),
    (3412, "Steam Collector", (69, 1), Collector),
    (3414, "Steam Scrambler", (69, 1), Scrambler),
    (3496, "Steam Revolver", (17, 0), Revolver),
    (3498, "Steam Launcher", (17, 1), Launcher),
    (3592, "Steam Pipe", (17, 0), Pipe),
    (3752, "Steam Funnel", (69, 1), Funnel),
    (3754, "Steam Funnel - Up", (69, 1), FunnelUp),
    (3756, "Steam Funnel - Down", (69, 1), FunnelDown),
    (3766, "Steam Crossover", (69, 1), Crossover),
    (3768, "Steam Crank", (69, 1), Crank),
    (3770, "Steam Lamp", (17, 0), Lamp),
    (3772, "Steam Spikes", (45, 9), Spikes),
];

/// The role of an item, if the item file describes it as expected.
pub(super) fn role(raw: u32, name: &str, acts: (u8, u8)) -> Option<Role> {
    let mut all = KNOWN.iter();
    let known = all.find(|k| u32::from(k.0) == raw && k.1 == name && k.2 == acts);
    known.map(|k| k.3)
}

impl Role {
    pub fn is_solid(self) -> bool {
        !matches!(
            self,
            Pipe | Vent | Lamp | Spikes | Door | Stomper | Revolver
        )
    }
    /// Whether a punch turns it.
    pub fn is_turned(self) -> bool {
        matches!(self, Crank | Door)
    }
    /// Milliseconds that it stays on.
    fn lasts(self) -> Option<u64> {
        match self {
            Vent | Launcher => Some(3_000),
            Lamp => Some(10_000),
            _ => None,
        }
    }
    /// Where it gives steam to by itself.
    pub fn gives(self) -> Option<Dir> {
        match self {
            Stomper => Some(Down),
            Revolver => Some(Up),
            _ => None,
        }
    }
    pub fn purpose(self) -> &'static str {
        match self {
            Tube | Pipe => "Leads steam on, straight if it can.",
            Vent => "Leads steam on, and burns players for a moment.",
            Launcher => "Leads steam on, and throws players up for a moment.",
            Level => "Leads steam from side to side.",
            Upright => "Leads steam up and down.",
            Crank => "Leads steam one way. Punch it to turn it.",
            Crossover => "Leads steam two ways that do not meet.",
            Funnel | FunnelUp | FunnelDown => "Leads steam from three sides to the fourth.",
            Valve => "Sends steam from above or below to each side in turn.",
            Scrambler => "Sends steam anywhere.",
            Collector => "Keeps steam until it has enough for every way.",
            Lamp => "Shines for a while with steam from below.",
            Spikes => "Come up and go down with steam from below.",
            Door => "Steam or a punch opens and closes it.",
            Stomper => "Jump on it for steam below.",
            Revolver => "Run through it for steam above.",
        }
    }
}

/// What a block of steam knows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Steam {
    pub role: Role,
    /// A door that is open, spikes that are up, or a crank that leads up and down.
    #[serde(default)]
    pub on: bool,
    /// When a light or the like goes out, in milliseconds of the day.
    #[serde(default)]
    pub until: u64,
    /// What a collector has, and since when.
    #[serde(default)]
    pub charge: u8,
    #[serde(default)]
    pub since: u64,
}
impl Steam {
    pub fn new(role: Role) -> Self {
        Self {
            role,
            ..Self::default()
        }
    }
    pub fn is_on(self, now: u64) -> bool {
        // A clock that was set back must not leave a lamp on for longer than it lasts.
        let lasts = self.role.lasts().unwrap_or(0);
        self.on || now < self.until && self.until - now <= lasts
    }
    /// After a punch.
    pub fn turned(self) -> Option<Self> {
        let on = !self.on;
        self.role.is_turned().then_some(Self { on, ..self })
    }
    /// For the wrench.
    pub fn told(self, now: u64) -> &'static str {
        match (self.role, self.is_on(now)) {
            (Door, true) => ". It is open",
            (Door, false) => ". It is closed",
            (Spikes, true) => ". They are up",
            (Spikes, false) => ". They are down",
            (Crank, true) => ". It leads up and down",
            (Crank, false) => ". It leads from side to side",
            (Lamp | Vent | Launcher, true) => ". It is on",
            (Lamp | Vent | Launcher, false) => ". It is off",
            _ => "",
        }
    }
}

/// A block of steam in a world. `left` is the side it looks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Pipework {
    pub left: bool,
    pub steam: Steam,
}
impl Pipework {
    fn side(self) -> Dir {
        [Right, Left][usize::from(self.left)]
    }
    /// Whether steam that moves this way can go in.
    fn takes(self, way: Dir) -> bool {
        match self.steam.role {
            Level => !way.upright(),
            Upright => way.upright(),
            Crank => way.upright() == self.steam.on,
            Funnel => way.back() != self.side(),
            FunnelUp => way != Down,
            FunnelDown => way != Up,
            Lamp | Spikes => way == Up,
            Stomper | Revolver => false,
            _ => true,
        }
    }
}

/// What a burst of steam does to the blocks it reaches. `see` finds the block of a tile,
/// `held` tells whether somebody is in it, and `below` gives a number below another by chance.
pub(super) fn burst(
    (start, way): (Spot, Dir),
    now: u64,
    see: impl Fn(Spot) -> Option<Pipework>,
    held: impl Fn(Spot) -> bool,
    below: &mut dyn FnMut(u64) -> u64,
) -> BTreeMap<Spot, Pipework> {
    let mut work: BTreeMap<Spot, Pipework> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut streams = VecDeque::from([(start, way, 0)]);
    while let Some((from, way, far)) = streams.pop_front() {
        let look = |spot: Spot| work.get(&spot).copied().or_else(|| see(spot));
        let on = |spot: Spot, way: Dir| {
            let next = way.from(spot)?;
            look(next).filter(|p| p.takes(way)).map(|p| (next, p))
        };
        if far >= REACH || seen.len() >= WORK {
            continue;
        }
        let Some((spot, old)) = on(from, way) else {
            continue;
        };
        // Steam that goes round in a circle ends where it began.
        if !seen.insert((spot, way)) {
            continue;
        }
        let ways_on = || {
            let all = Dir::ALL.into_iter().filter(|d| *d != way.back());
            all.filter(|d| on(spot, *d).is_some()).collect::<Vec<_>>()
        };
        let mut new = old;
        let mut leaves = Vec::new();
        match old.steam.role {
            Tube | Pipe | Vent | Launcher => {
                let mut ways = [way, way.turned(1), way.turned(3)].into_iter();
                leaves.extend(ways.find(|d| on(spot, *d).is_some()));
            }
            Level | Upright | Crank => leaves.push(way),
            // From one side down or from above to the other side, and back. Mirrored if it
            // looks to the left.
            Crossover => leaves.push(match way.upright() == old.left {
                true => way.turned(1),
                false => way.turned(3),
            }),
            Funnel => leaves.push(old.side()),
            FunnelUp => leaves.push(Up),
            FunnelDown => leaves.push(Down),
            Valve if way.upright() => {
                leaves.push(old.side());
                new.left = !old.left;
            }
            Valve => leaves.push(way),
            Scrambler => {
                let ways = ways_on();
                if !ways.is_empty() {
                    leaves.push(ways[below(ways.len() as u64) as usize % ways.len()]);
                }
            }
            Collector => {
                let ways = ways_on();
                let fresh = now.saturating_sub(old.steam.since) <= KEEPS;
                let charge = if fresh { old.steam.charge } else { 0 } + 1;
                let full = !ways.is_empty() && usize::from(charge) >= ways.len();
                new.steam.charge = if full { 0 } else { charge.min(3) };
                new.steam.since = now;
                if full {
                    leaves = ways;
                }
            }
            // Nobody gets stuck in a door that closes, or is hit by spikes that come up.
            Door if old.steam.on && held(spot) => {}
            Spikes if !old.steam.on && held(spot) => {}
            Door | Spikes => new.steam.on = !old.steam.on,
            Lamp | Stomper | Revolver => {}
        }
        if let Some(lasts) = new.steam.role.lasts() {
            new.steam.until = now + lasts;
        }
        if new != old {
            work.insert(spot, new);
        }
        streams.extend(leaves.into_iter().map(|d| (spot, d, far + 1)));
    }
    work
}

fn tile_of(x: f32, y: f32) -> Option<Spot> {
    (x >= 0. && y >= 0.).then_some((x as u32, y as u32))
}
fn role_at(world: &WorldInstance, (x, y): Spot) -> Option<Role> {
    match blocks::find(world.get_tile(x, y)?.fg_raw)?.kind {
        blocks::Kind::Steam(role) => Some(role),
        _ => None,
    }
}

/// The block that somebody sets off by a step: a stomper they land on, or a revolver they run
/// through.
fn set_off(world: &WorldInstance, from: Aabb2D, to: Aabb2D) -> Option<Spot> {
    let feet = |b: Aabb2D| tile_of(b.x + b.width / 2., b.y + b.height - 0.05);
    let middle = |b: Aabb2D| tile_of(b.x + b.width / 2., b.y + b.height / 2.);
    let entered = |part: &dyn Fn(Aabb2D) -> Option<Spot>, role| {
        let spot = part(to).filter(|s| part(from) != Some(*s))?;
        (role_at(world, spot) == Some(role)).then_some(spot)
    };
    let landed = entered(&feet, Stomper).filter(|_| to.y > from.y);
    landed.or_else(|| {
        let runs = middle(from).map(|m| m.0) != middle(to).map(|m| m.0);
        entered(&middle, Revolver).filter(|_| runs)
    })
}

/// Steam that is on its way, in all worlds. Nothing of it matters after a restart.
#[derive(Default)]
pub(super) struct Boiler {
    /// Blocks set off since the last step, with whoever did it.
    waiting: Vec<(WorldId, Spot, AccountId)>,
    /// When each block may be set off again.
    rests: BTreeMap<(WorldId, Spot), u64>,
    /// Blocks that go out by themselves, and when.
    lit: BTreeMap<(WorldId, Spot), u64>,
}
impl Boiler {
    /// Whether steam or spikes burn somebody.
    pub fn burns(&self, state: &EngineState, id: PlayerId, now: u64) -> bool {
        let Some(player) = state.players.get(&id) else {
            return false;
        };
        let (Some(world), b) = (state.worlds.get(&player.world_id), &player.body) else {
            return false;
        };
        const SKIN: f32 = 0.1;
        let columns = (b.x + SKIN).max(0.) as u32..=(b.x + b.width - SKIN).max(0.) as u32;
        let rows = (b.y + SKIN).max(0.) as u32..=(b.y + b.height - SKIN).max(0.) as u32;
        let mut touched = columns.flat_map(|x| rows.clone().map(move |y| (x, y)));
        touched.any(|spot| match role_at(world, spot) {
            Some(Spikes) => world
                .get_tile(spot.0, spot.1)
                .is_some_and(|t| t.flags.0 & crate::worlds::flags::HAZARD.0 != 0),
            Some(Vent) => self
                .lit
                .get(&(player.world_id.clone(), spot))
                .is_some_and(|until| now < *until),
            _ => false,
        })
    }
    /// Notes what a step sets off. Whatever is too much for one step is left out.
    pub fn step_on(
        &mut self,
        (world, from, to): (&WorldInstance, Aabb2D, Aabb2D),
        id: &WorldId,
        account: AccountId,
        now: u64,
    ) {
        let Some(spot) = set_off(world, from, to) else {
            return;
        };
        self.note((id.clone(), spot), account, now);
    }
    fn note(&mut self, key: (WorldId, Spot), account: AccountId, now: u64) {
        // The clock may have been set back.
        let rests = |t: &u64| now < *t && *t - now <= REST;
        if !self.rests.get(&key).is_some_and(rests) && self.waiting.len() < BURSTS {
            let (world, spot) = key.clone();
            self.rests.insert(key, now + REST);
            self.waiting.push((world, spot, account));
        }
    }
}

impl Connections {
    /// Lets the steam out that was set off, and darkens what has gone out.
    pub(super) async fn steam_step(&mut self, state: &mut EngineState, now: u64) {
        self.boiler
            .rests
            .retain(|_, t| now < *t && *t - now <= REST);
        for (world, spot, account) in std::mem::take(&mut self.boiler.waiting) {
            let way = state
                .worlds
                .get(&world)
                .and_then(|w| role_at(w, spot)?.gives());
            let Some(way) = way else { continue };
            let bodies: Vec<_> = state
                .players
                .values()
                .filter(|p| p.world_id == world)
                .map(|p| p.body)
                .collect();
            let held = |(x, y): Spot| bodies.iter().any(|b| crate::building::overlaps(*b, x, y));
            let farm = &mut self.farm;
            let below = &mut |n| farm.below(n);
            // Without room for more edits this one is left out, like a jump that missed.
            let Ok(Some(lit)) = self
                .ledger
                .steam_later(&world, (spot, way), now, held, below)
                .await
            else {
                continue;
            };
            let Lit { ticket, tiles } = lit;
            for (place, cell, steam) in tiles {
                if steam.role.lasts().is_some() {
                    let key = (world.clone(), place);
                    self.boiler.lit.insert(key, steam.until);
                }
                let there = signs::attachment(cell.fg_raw, &signs::Words::Steam(steam));
                self.unconfirmed.push(Unconfirmed {
                    ticket,
                    account,
                    change: Change::Tile {
                        world: world.clone(),
                        place,
                        frame: tile_frame(place.0, place.1, cell, Some(&there)),
                        experience: 0,
                        seen: Vec::new(),
                    },
                });
                if let Some(map) = state.worlds.get_mut(&world) {
                    let _ = map.set_tile(place.0, place.1, cell);
                }
            }
        }
        let over = |until: &u64| *until <= now || *until - now > 10_000;
        let out: Vec<_> = self.boiler.lit.iter().filter(|l| over(l.1)).collect();
        let out: Vec<_> = out.into_iter().map(|l| l.0.clone()).collect();
        for key in out {
            self.boiler.lit.remove(&key);
            let (world, (x, y)) = key;
            let Some(map) = state.worlds.get(&world) else {
                continue;
            };
            // Something else may be there by now.
            let Some(cell) = map
                .get_tile(x, y)
                .filter(|_| role_at(map, (x, y)).is_some())
            else {
                continue;
            };
            let (raw, farm) = (cell.fg_raw, &self.farm);
            let there = tools::attached(&self.ledger, farm, &world, raw, (x, y), now).await;
            let mut frame = tile_frame(x, y, cell, there.as_ref());
            if let Some(lock) = self.ledger.fence(&world, (x, y)).await {
                locks::cover_frame(&mut frame, lock);
            }
            let here = |i: &usize| self.here(state, *i).is_some_and(|(_, w)| w == world);
            let to = (0..LIMIT).filter(here).fold(0, |all, i| all | 1 << i);
            self.hub.push(to, frame);
        }
    }
}

#[cfg(test)]
mod tests;
