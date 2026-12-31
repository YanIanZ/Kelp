//! A fight of two teams with two pets each. It goes in rounds of two seconds: both sides choose,
//! then swaps come first, then whatever protects or helps, then the attacks. So nobody is at a
//! disadvantage with a slow connection, and a dialog can show all of it. Nothing here knows of
//! players or packets.
use super::powers::{power, Does, Element, Power};

/// Seconds of a round.
const ROUND: u32 = 2;
/// The side with more life left wins after so many.
pub(super) const LONGEST: u32 = 60;
pub(super) const LIFE: i32 = 100;
/// Percent that an element hits another one harder, or less hard.
const EDGE: i32 = 25;

pub(super) fn rounds(seconds: u32) -> u32 {
    seconds.div_ceil(ROUND)
}

/// Changes the weather for both sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::listener) enum Sky {
    PurpleHaze,
    Firestorm,
    ToxicCloud,
    CountSheep,
    SoothingMist,
}
impl Sky {
    pub fn name(self) -> &'static str {
        match self {
            Self::PurpleHaze => "Purple Haze",
            Self::Firestorm => "Firestorm",
            Self::ToxicCloud => "Toxic Cloud",
            Self::CountSheep => "Counting Sheep",
            Self::SoothingMist => "Soothing Mist",
        }
    }
    pub fn told(self) -> &'static str {
        match self {
            Self::PurpleHaze => "Fire hits 25% more and the others 25% less for 5 rounds",
            Self::Firestorm => "8 damage to both sides in each of 5 rounds",
            Self::ToxicCloud => "4 damage to both sides every 5 seconds for 30 rounds",
            Self::CountSheep => "both pets sleep for 4 rounds",
            Self::SoothingMist => "heals both sides by 6 every 5 seconds for 15 rounds",
        }
    }
    /// How long it lasts, how often it does something, and what.
    fn acts(self) -> (u32, u32, i32) {
        match self {
            Self::PurpleHaze => (10, 0, 0),
            Self::Firestorm => (10, 2, 8),
            Self::ToxicCloud => (60, 5, 4),
            Self::CountSheep => (8, 0, 0),
            Self::SoothingMist => (30, 5, -6),
        }
    }
}

/// Something that stays on a pet for a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum What {
    Stunned,
    Frozen,
    Asleep,
    Held,
    Burning,
    Wounded,
    Weak,
    Cursed,
    Confused,
    Chilled,
    Doomed,
    Spores,
    Rusty,
    Toastie,
    Dodging,
    Blocking,
    Mending,
    Raging,
    Lucky,
    Shielded,
    Thorns,
    Claws,
    Bouncy,
    Soaking,
    Rising,
    Slippery,
    Surprise,
    Charged,
    Furious,
}
use What::*;
impl What {
    fn helps(self) -> bool {
        self as u8 >= Dodging as u8
    }
    fn name(self) -> &'static str {
        match self {
            Stunned => "stunned",
            Frozen => "frozen",
            Asleep => "asleep",
            Held => "cannot swap",
            Burning => "burning",
            Wounded => "cannot heal",
            Weak => "weakened",
            Cursed => "unlucky",
            Confused => "confused",
            Chilled => "chilled",
            Doomed => "doomed",
            Spores => "full of spores",
            Rusty => "corroded",
            Toastie => "toasted",
            Dodging => "dodging",
            Blocking => "blocking",
            Mending => "healing",
            Raging => "stronger",
            Lucky => "lucky",
            Shielded => "shielded",
            Thorns => "thorny",
            Claws => "claws out",
            Bouncy => "bouncy",
            Soaking => "absorbing",
            Rising => "ready to rise",
            Slippery => "ready to slip away",
            Surprise => "up to something",
            Charged => "charged",
            Furious => "furious",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Mark {
    what: What,
    since: u32,
    until: u32,
    amount: i32,
}

/// How often something that comes every few seconds came after `from` and not after `to`.
fn times(every: u32, (since, until): (u32, u32), (from, to): (u32, u32)) -> i32 {
    let passed = |at: u32| at.min(until).saturating_sub(since) / every;
    passed(to).saturating_sub(passed(from)) as i32
}

/// Numbers from a seed, so that a fight can be repeated in a test.
#[derive(Clone, Debug)]
struct Chance(u64);
impl Chance {
    fn below(&mut self, n: i32) -> i32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n.max(1) as u64) as i32
    }
    fn hits(&mut self, percent: i32) -> bool {
        percent > 0 && self.below(100) < percent
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::listener) enum Move {
    Use(usize),
    Swap,
    Wait,
}

#[derive(Clone, Debug)]
pub(super) struct Pet {
    pub name: String,
    pub powers: [&'static Power; 3],
    pub life: i32,
    pub most: i32,
    /// Seconds until each power can be used again.
    rest: [i32; 3],
    marks: Vec<Mark>,
    uses: i32,
    /// Until when nothing bad is shrugged off again.
    dry: u32,
    dawned: bool,
}
impl Pet {
    /// None unless all three items have a power.
    pub fn new(name: &str, items: [u16; 3]) -> Option<Self> {
        let [a, b, c] = items.map(power);
        let powers = [a?, b?, c?];
        let mammoth = powers.iter().any(|p| p.does == Does::Mammoth);
        let most = if mammoth { LIFE * 13 / 10 } else { LIFE };
        Some(Self {
            name: name.into(),
            powers,
            life: most,
            most,
            rest: [0; 3],
            marks: Vec::new(),
            uses: 0,
            dry: 0,
            dawned: false,
        })
    }
    pub fn hurt_by(mut self, lost: i32) -> Self {
        self.life = (self.most - lost).clamp(0, self.most);
        self
    }
    pub fn tougher(mut self, percent: i32) -> Self {
        self.most = self.most * percent / 100;
        self.life = self.most;
        self
    }
    pub fn element(&self) -> Element {
        self.powers[0].element
    }
    fn always(&self, does: Does) -> bool {
        self.powers.iter().any(|p| p.does == does)
    }
    fn has(&self, what: What) -> bool {
        self.marks.iter().any(|m| m.what == what)
    }
    fn sum(&self, what: What) -> i32 {
        let all = self.marks.iter().filter(|m| m.what == what);
        all.map(|m| m.amount).sum()
    }
    fn lose(&mut self, what: What) -> bool {
        let before = self.marks.len();
        self.marks.retain(|m| m.what != what);
        self.marks.len() < before
    }
    fn acts(&self) -> bool {
        self.life > 0 && ![Stunned, Frozen, Asleep].iter().any(|w| self.has(*w))
    }
    /// What is on it now, and for how many rounds.
    pub fn told(&self, now: u32) -> String {
        let mut all: Vec<String> = Vec::new();
        for mark in &self.marks {
            let left = rounds(mark.until.saturating_sub(now + 1).max(1));
            let text = match mark.what {
                Rusty => format!("{} {}x", mark.what.name(), mark.amount / 10),
                Charged => mark.what.name().into(),
                what => format!("{} ({left})", what.name()),
            };
            if !all.contains(&text) {
                all.push(text);
            }
        }
        all.join(", ")
    }
}

#[derive(Clone, Debug)]
pub(super) struct Team {
    pub name: String,
    pub pets: [Pet; 2],
    /// Which one fights now.
    pub out: usize,
    slow: u32,
    quick: u32,
}
impl Team {
    /// None if both are knocked out.
    pub fn new(name: &str, pets: [Pet; 2], first: usize) -> Option<Self> {
        let out = [first, 1 - first].into_iter().find(|n| pets[*n].life > 0)?;
        Some(Self {
            name: name.into(),
            pets,
            out,
            slow: 0,
            quick: 0,
        })
    }
    pub fn front(&self) -> &Pet {
        &self.pets[self.out]
    }
    pub fn back(&self) -> &Pet {
        &self.pets[1 - self.out]
    }
    fn share(&self) -> i32 {
        let all = |of: fn(&Pet) -> i32| self.pets.iter().map(of).sum::<i32>();
        all(|p| p.life) * 1000 / all(|p| p.most).max(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Won(usize),
    Draw,
}

#[derive(Clone, Debug)]
pub(super) struct Battle {
    pub teams: [Team; 2],
    /// Seconds.
    pub now: u32,
    sky: Option<(Sky, u32)>,
    /// What happened in the last round.
    pub log: Vec<String>,
    pub end: Option<End>,
    chance: Chance,
}

impl Battle {
    pub fn new(teams: [Team; 2], seed: u64) -> Self {
        Self {
            teams,
            now: 0,
            sky: None,
            log: Vec::new(),
            end: None,
            chance: Chance(seed),
        }
    }
    pub fn round(&self) -> u32 {
        self.now / ROUND + 1
    }
    pub fn sky(&self) -> Option<(Sky, u32)> {
        let (sky, since) = self.sky?;
        let left = (since + sky.acts().0).saturating_sub(self.now);
        Some((sky, rounds(left)))
    }
    /// Rounds until a power of the pet in front can be used.
    pub fn rests(&self, side: usize, n: usize) -> u32 {
        rounds(self.teams[side].front().rest[n].max(0) as u32)
    }

    /// Why somebody cannot do this now.
    pub fn allows(&self, side: usize, step: Move) -> Result<(), &'static str> {
        let team = &self.teams[side];
        let pet = team.front();
        if self.end.is_some() {
            return Err("The battle is over.");
        }
        match step {
            Move::Wait => Ok(()),
            Move::Swap if team.back().life <= 0 => Err("Your other pet cannot fight any more."),
            Move::Swap if [Frozen, Asleep, Held].iter().any(|w| pet.has(*w)) => {
                Err("Your pet cannot swap now.")
            }
            Move::Swap => Ok(()),
            Move::Use(n) if n >= 3 => Err("There is no such power."),
            Move::Use(n) if pet.powers[n].always() => Err("This power works by itself."),
            Move::Use(_) if !pet.acts() => Err("Your pet cannot do anything now."),
            Move::Use(n) if pet.rest[n] > 0 => Err("This power still rests."),
            Move::Use(_) => Ok(()),
        }
    }
    /// Whether a side has nothing to choose.
    pub fn idles(&self, side: usize) -> bool {
        let all = [Move::Use(0), Move::Use(1), Move::Use(2), Move::Swap];
        all.iter().all(|step| self.allows(side, *step).is_err())
    }

    /// One round. What is not allowed counts as waiting.
    pub fn play(&mut self, steps: [Move; 2]) {
        self.log.clear();
        let ok = |side: usize| self.allows(side, steps[side]).is_ok();
        let steps = [0, 1].map(|side| if ok(side) { steps[side] } else { Move::Wait });
        for side in [0, 1] {
            if steps[side] == Move::Swap {
                self.swap(side);
            }
        }
        self.fall();
        let first = self.chance.below(2) as usize;
        let mut order = [first, 1 - first];
        order.sort_by_key(|side| match steps[*side] {
            Move::Use(n) => self.teams[*side].front().powers[n].strikes(),
            _ => false,
        });
        let chosen = [0, 1].map(|side| self.teams[side].out);
        for side in order {
            let Move::Use(n) = steps[side] else {
                continue;
            };
            // Whoever was knocked out, stunned or sent away before its turn does nothing.
            let team = &self.teams[side];
            if self.end.is_none() && team.out == chosen[side] && team.front().acts() {
                self.act(side, n);
                self.fall();
            }
        }
        if self.end.is_none() {
            self.pass();
            self.fall();
        }
        if self.end.is_none() && self.now >= LONGEST * ROUND {
            let shares = [0, 1].map(|side| self.teams[side].share());
            self.end = Some(match shares[0].cmp(&shares[1]) {
                std::cmp::Ordering::Greater => End::Won(0),
                std::cmp::Ordering::Less => End::Won(1),
                std::cmp::Ordering::Equal => End::Draw,
            });
            self.log.push("The time is up!".into());
        }
    }
    pub fn give_up(&mut self, side: usize) {
        if self.end.is_none() {
            let text = format!("{} gave up.", self.teams[side].name);
            self.log = vec![text];
            self.end = Some(End::Won(1 - side));
        }
    }

    fn swap(&mut self, side: usize) {
        let team = &mut self.teams[side];
        let old = &mut team.pets[team.out];
        old.marks.clear();
        old.uses = 0;
        team.out = 1 - team.out;
        let text = format!("{} jumps in for {}.", team.front().name, team.back().name);
        self.log.push(text);
        let foe = &mut self.teams[1 - side];
        let pet = &mut foe.pets[foe.out];
        let hits = pet.sum(Surprise);
        if pet.lose(Surprise) {
            self.log.push("Surprise!".into());
            for n in [0, 1] {
                self.hurt(side, n, hits);
            }
        }
    }

    /// Uses a power of the pet in front, which may.
    fn act(&mut self, side: usize, n: usize) {
        let team = &mut self.teams[side];
        let pet = &mut team.pets[team.out];
        let power = pet.powers[n];
        let quick = if pet.always(Does::Windspeed) { 2 } else { 0 };
        let chilled = if pet.lose(Chilled) { 2 } else { 0 };
        pet.rest[n] = (power.rest as i32 - quick).max(1) + chilled;
        let (name, fails) = (pet.name.clone(), pet.sum(Confused));
        if self.chance.hits(fails) {
            let text = format!("{name} tries {} and stumbles.", power.name);
            return self.log.push(text);
        }
        self.log.push(format!("{name} uses {}!", power.name));
        let foe = 1 - side;
        let good = |m: &Mark| m.what.helps();
        let mut hits = power.hits;
        let own = &mut self.teams[side];
        let own = &mut own.pets[own.out];
        match power.does {
            Does::Static => {
                own.uses = (own.uses + 1).min(10);
                hits *= own.uses;
            }
            Does::Random => hits = 1 + self.chance.below(hits),
            Does::Radiation => match own.marks.iter().position(good) {
                Some(at) => {
                    own.marks.remove(at);
                }
                None => return self.log.push("It fizzles.".into()),
            },
            Does::Pollen => {
                hits += 15 * own.marks.iter().filter(|m| good(m)).count() as i32;
                own.marks.retain(|m| !good(m));
            }
            Does::Cookies => {
                hits = 10 * own.marks.iter().filter(|m| !good(m)).count() as i32;
                own.marks.retain(good);
                if hits == 0 {
                    return self.log.push("Nothing ails it.".into());
                }
            }
            Does::Hurl => {
                let other = self.teams[side].out ^ 1;
                let thrown = &mut self.teams[side].pets[other];
                hits = thrown.life / 2;
                if thrown.life <= 0 {
                    return self.log.push("There is nobody to throw.".into());
                }
                thrown.life = 0;
                let text = format!("{} is thrown!", thrown.name);
                self.log.push(text);
                for n in [0, 1] {
                    self.hurt(foe, n, hits);
                }
                return;
            }
            Does::Unearthly => {
                let theirs = &mut self.teams[foe];
                let theirs = &mut theirs.pets[theirs.out];
                if let Some(at) = theirs.marks.iter().position(|m| !good(m)) {
                    theirs.marks.remove(at);
                    hits += 15;
                }
            }
            _ => {}
        }
        if !power.strikes() {
            return self.apply(side, power, 0);
        }
        let there = self.teams[foe].out;
        if let Some(dealt) = self.strike(side, power, hits) {
            match power.does {
                Does::Both => self.hurt(foe, 1 - there, dealt),
                Does::Pierce if self.teams[foe].pets[there].life <= 0 => {
                    self.hurt(foe, 1 - there, dealt);
                }
                _ => self.apply(side, power, dealt),
            }
        } else if matches!(
            power.does,
            Does::Dodge(_) | Does::Recoil(_) | Does::Dizzy(_)
        ) {
            // These happen whether it hits or not.
            self.apply(side, power, 0);
        }
    }

    /// What a power is worth against the pet in front of the other side, without luck.
    fn worth(&self, side: usize, power: &Power, element: Element, hits: i32) -> i32 {
        let (own, foe) = (self.teams[side].front(), self.teams[1 - side].front());
        let mut percent = 100;
        if element.beats() == foe.element() {
            percent += EDGE;
        } else if foe.element().beats() == element {
            percent -= EDGE;
        }
        percent += match power.does {
            Does::Against(other, more) if other == foe.element() => more,
            Does::Through(more) if foe.has(Dodging) || foe.has(Blocking) => more,
            Does::Desperate => 100 - own.life * 100 / own.most.max(1),
            _ => 0,
        };
        percent += own.sum(Raging) + own.sum(Furious) - own.sum(Cursed);
        percent += foe.sum(Weak) + foe.sum(Cursed) + foe.sum(Rusty) - foe.sum(Shielded);
        if foe.always(Does::Stubborn) {
            percent -= 25;
        }
        if matches!(self.sky, Some((Sky::PurpleHaze, _))) {
            let fire = element == Element::Fire;
            percent += if fire { 25 } else { -25 };
        }
        let charged = if own.has(Charged) { 150 } else { 100 };
        hits * percent.max(0) / 100 * charged / 100
    }

    /// Hits the pet in front of the other side. The damage, or nothing if it did not get through.
    fn strike(&mut self, side: usize, power: &Power, hits: i32) -> Option<i32> {
        let foe = 1 - side;
        let element = match power.does {
            Does::Rainbow => Element::ALL[self.chance.below(4) as usize],
            _ => power.element,
        };
        let (me, there) = (self.teams[side].out, self.teams[foe].out);
        let target = &mut self.teams[foe].pets[there];
        let name = target.name.clone();
        if power.dodgeable() {
            if target.lose(Slippery) {
                self.log.push(format!("{name} slips away!"));
                if self.teams[foe].back().life > 0 {
                    self.swap(foe);
                    self.mark(foe, Dodging, (4, true), 0);
                }
                return None;
            }
            let soars = target.always(Does::Soaring) && self.chance.hits(25);
            if soars || self.teams[foe].pets[there].has(Dodging) {
                self.log.push(format!("{name} dodges."));
                return None;
            }
        }
        if power.blockable() && self.teams[foe].pets[there].has(Blocking) {
            self.log.push(format!("{name} blocks."));
            return None;
        }
        let mut dealt = self.worth(side, power, element, hits);
        let own = &mut self.teams[side].pets[me];
        own.lose(Charged);
        let lucky = own.sum(Lucky);
        if dealt > 0 && self.chance.hits(lucky) {
            self.log.push("Lucky!".into());
            dealt *= 2;
        }
        let target = &mut self.teams[foe].pets[there];
        if target.lose(Bouncy) {
            self.log.push("It bounces back!".into());
            self.hurt(side, me, dealt);
            return None;
        }
        if target.has(Soaking) {
            self.log.push(format!("{name} absorbs it."));
            self.heal(foe, there, dealt);
            return None;
        }
        let (back, thorns) = (target.sum(Claws), target.sum(Thorns));
        target.lose(Claws);
        self.hurt(foe, there, dealt);
        if power.does == Does::Drain {
            self.heal(side, me, dealt);
        }
        self.hurt(side, me, back + thorns);
        Some(dealt)
    }

    /// Everything that a power does besides its damage.
    fn apply(&mut self, side: usize, power: &Power, dealt: i32) {
        let foe = 1 - side;
        // What an attack leaves behind counts from the next round on.
        let later = power.strikes();
        let out = self.teams[side].out;
        match power.does {
            Does::Stun(s) => self.mark(foe, Stunned, (s, true), 0),
            Does::Freeze(s) => self.mark(foe, Frozen, (s, true), 0),
            Does::Hold(s) => self.mark(foe, Held, (s, true), 0),
            Does::Burn(n, s) => self.lasts(foe, Burning, s, n),
            Does::Dance(n, s) => {
                self.lasts(foe, Burning, s, n);
                self.mark(foe, Stunned, (s, true), 0);
            }
            Does::Web => {
                self.lasts(foe, Burning, 5, 4);
                self.mark(foe, Held, (5, true), 0);
            }
            Does::Wound(s) => self.mark(foe, Wounded, (s, true), 0),
            Does::Weak(n, s) => self.mark(foe, Weak, (s, true), n),
            Does::Curse(s) => self.mark(foe, Cursed, (s, true), 25),
            Does::Blunder(n, s) => self.mark(foe, Confused, (s, true), n),
            Does::Chill(s) => self.mark(foe, Chilled, (s, true), 0),
            Does::Slow(s) => self.teams[foe].slow = self.now + s,
            Does::Longer(n) => {
                let there = self.teams[foe].out;
                let rests = &mut self.teams[foe].pets[there].rest;
                rests.iter_mut().filter(|r| **r > 0).for_each(|r| *r += n);
            }
            Does::Shove | Does::Haunt if self.teams[foe].back().life > 0 => {
                let there = self.teams[foe].out;
                let marks = std::mem::take(&mut self.teams[foe].pets[there].marks);
                self.swap(foe);
                if power.does == Does::Haunt {
                    self.teams[foe].pets[1 - there].marks.extend(marks);
                }
            }
            Does::Doom(s) => self.lasts(foe, Doomed, s, 0),
            Does::Spores(n, s) => self.lasts(foe, Spores, s, n),
            Does::Toastie => self.lasts(foe, Toastie, 15, 2),
            Does::Phantom => self.lasts(foe, Mending, 10, (dealt / 10).max(1)),
            Does::Rust => {
                let there = self.teams[foe].out;
                let old = self.teams[foe].pets[there].sum(Rusty);
                self.mark(foe, Rusty, (10, true), (old + 10).min(200));
            }
            Does::Dodge(s) => self.mark(side, Dodging, (s, later), 0),
            Does::Block(s) => self.mark(side, Blocking, (s, later), 0),
            Does::Heal(n) => self.heal(side, out, n),
            Does::HealOther(n) => self.heal(side, 1 - out, n),
            Does::Mend(n, s) => self.lasts(side, Mending, s, n),
            Does::Tongue => {
                self.heal(side, out, 40);
                self.lasts(side, Burning, 7, 5);
            }
            Does::Rage(n, s) => self.mark(side, Raging, (s, later), n),
            Does::Ginger(s) => {
                self.mark(side, Raging, (s, later), 25);
                self.teams[side].quick = self.now + s;
            }
            Does::Quick(s) => self.teams[side].quick = self.now + s,
            Does::Luck(n, s) => self.mark(side, Lucky, (s, later), n),
            Does::Shell(n, s) => self.mark(side, Shielded, (s, later), n),
            Does::Thorns(n, s) => self.mark(side, Thorns, (s, later), n),
            Does::Counter(n, s) => self.mark(side, Claws, (s, later), n),
            Does::Bounce(s) => self.mark(side, Bouncy, (s, later), 0),
            Does::Soak(s) => self.mark(side, Soaking, (s, later), 0),
            Does::Rise(s, n) => self.mark(side, Rising, (s, later), n),
            Does::Slip(s) => self.mark(side, Slippery, (s, later), 0),
            Does::Surprise(s) => self.mark(side, Surprise, (s, true), power.hits),
            Does::Charge => self.mark(side, Charged, (4 * LONGEST, true), 0),
            Does::Recoil(n) => self.hurt(side, out, n),
            Does::Dizzy(s) => self.mark(side, Stunned, (s, true), 0),
            Does::Fury(_) => self.mark(side, Furious, (10, true), 25),
            Does::MindSwap => {
                let there = self.teams[foe].out;
                let mut take = |side: usize, n: usize, helps: bool| {
                    let marks = &mut self.teams[side].pets[n].marks;
                    let (taken, kept) = marks.iter().partition(|m| m.what.helps() == helps);
                    *marks = kept;
                    taken
                };
                let bad: Vec<Mark> = take(side, out, false);
                let good: Vec<Mark> = take(foe, there, true);
                self.teams[side].pets[out].marks.extend(good);
                self.teams[foe].pets[there].marks.extend(bad);
            }
            Does::Weather(sky) => {
                self.sky = Some((sky, self.now));
                self.log
                    .push(format!("The weather turns to {}.", sky.name()));
                if sky == Sky::CountSheep {
                    for side in [0, 1] {
                        self.mark(side, Asleep, (sky.acts().0, true), 0);
                    }
                }
            }
            _ => {}
        }
    }

    /// Puts something on a pet that counts by rounds. With `later` this round is not one of them.
    fn mark(&mut self, side: usize, what: What, (seconds, later): (u32, bool), amount: i32) {
        let until = self.now + rounds(seconds) * ROUND + u32::from(later);
        self.put(side, what, until, self.now + 3, amount);
    }
    /// The same for something that counts by seconds.
    fn lasts(&mut self, side: usize, what: What, seconds: u32, amount: i32) {
        self.put(side, what, self.now + seconds, self.now + 1, amount);
    }
    fn put(&mut self, side: usize, what: What, mut until: u32, least: u32, amount: i32) {
        let now = self.now;
        let team = &mut self.teams[side];
        let pet = &mut team.pets[team.out];
        if pet.life <= 0 {
            return;
        }
        if !what.helps() {
            if pet.always(Does::Duck) && pet.dry <= now {
                pet.dry = now + 30;
                let text = format!("{} shrugs it off.", pet.name);
                return self.log.push(text);
            }
            if pet.always(Does::Ladybug) {
                until = (until - 2).max(least);
            }
        }
        // Fire and toasties add up.
        if !matches!(what, Burning | Toastie) {
            pet.lose(what);
        }
        pet.marks.push(Mark {
            what,
            since: now,
            until,
            amount,
        });
    }

    fn hurt(&mut self, side: usize, n: usize, amount: i32) {
        let pet = &mut self.teams[side].pets[n];
        if amount > 0 && pet.life > 0 {
            pet.life = (pet.life - amount).max(0);
            let text = format!("{} loses {amount}.", pet.name);
            self.log.push(text);
        }
    }
    fn heal(&mut self, side: usize, n: usize, amount: i32) {
        let pet = &mut self.teams[side].pets[n];
        if amount <= 0 || pet.life <= 0 {
            return;
        }
        let text = match pet.has(Wounded) {
            true => format!("{} cannot heal.", pet.name),
            false => {
                let healed = amount.min(pet.most - pet.life);
                pet.life += healed;
                format!("{} heals {healed}.", pet.name)
            }
        };
        self.log.push(text);
    }

    /// Two seconds go by.
    fn pass(&mut self) {
        let (from, to) = (self.now, self.now + ROUND);
        self.now = to;
        for side in [0, 1] {
            let team = &mut self.teams[side];
            let mut speed = ROUND as i32;
            if team.slow > from {
                speed /= 2;
            }
            if team.quick > from {
                speed *= 2;
            }
            for pet in &mut team.pets {
                pet.rest.iter_mut().for_each(|r| *r = (*r - speed).max(0));
            }
            let out = team.out;
            let (mut burns, mut mends) = (0, 0);
            for mark in &team.pets[out].marks {
                let span = (mark.since, mark.until);
                match mark.what {
                    Burning => burns += mark.amount * times(1, span, (from, to)),
                    Mending => mends += mark.amount * times(1, span, (from, to)),
                    Toastie => burns += mark.amount * times(3, span, (from, to)),
                    Spores if mark.until <= to => burns += mark.amount,
                    Doomed if mark.until <= to => burns += 10 * LIFE,
                    _ => {}
                }
            }
            self.heal(side, out, mends);
            self.hurt(side, out, burns);
            let clock = times(5, (0, u32::MAX), (from, to));
            let waits = self.teams[side].back();
            if clock > 0 && waits.life > 0 {
                let party = waits.powers.iter().find(|p| p.does == Does::Party);
                let party = party.map_or(0, |p| p.hits);
                let grows = waits.always(Does::Growganoth) && waits.life < waits.most;
                if grows {
                    self.heal(side, 1 - out, 7);
                }
                let there = self.teams[1 - side].out;
                self.hurt(1 - side, there, party);
            }
        }
        if let Some((sky, since)) = self.sky {
            let (long, every, amount) = sky.acts();
            if every > 0 {
                let amount = amount * times(every, (since, since + long), (from, to));
                for side in [0, 1] {
                    let out = self.teams[side].out;
                    self.hurt(side, out, amount);
                    self.heal(side, out, -amount);
                }
            }
            if since + long <= to {
                self.sky = None;
            }
        }
        for pet in self.teams.iter_mut().flat_map(|t| &mut t.pets) {
            pet.marks.retain(|m| m.until > to);
        }
    }

    /// Whoever has no life left goes, unless something brings it back.
    fn fall(&mut self) {
        for team in &mut self.teams {
            let out = team.out;
            let rises = team.pets[out].sum(Rising);
            if team.pets[out].life <= 0 && rises > 0 {
                let pet = &mut team.pets[out];
                pet.marks.clear();
                pet.life = pet.most * rises / 100;
                self.log.push(format!("{} rises again!", pet.name));
            }
            for n in [0, 1] {
                let (down, other) = (team.pets[n].life <= 0, &team.pets[1 - n]);
                if down && other.life > 0 && !other.dawned && other.always(Does::Dawn) {
                    team.pets[1 - n].dawned = true;
                    let pet = &mut team.pets[n];
                    pet.marks.clear();
                    pet.life = pet.most * 3 / 10;
                    self.log.push(format!("{} walks again!", pet.name));
                }
            }
            if team.pets[out].life <= 0 {
                team.pets[out].marks.clear();
                if team.pets[1 - out].life > 0 {
                    team.out = 1 - out;
                    let (old, new) = (&team.pets[out].name, &team.pets[1 - out].name);
                    let text = format!("{old} is knocked out. {new} jumps in.");
                    self.log.push(text);
                }
            }
        }
        let lost = [0, 1].map(|side: usize| self.teams[side].pets.iter().all(|p| p.life <= 0));
        self.end = self.end.or(match lost {
            [true, true] => Some(End::Draw),
            [true, false] => Some(End::Won(1)),
            [false, true] => Some(End::Won(0)),
            _ => None,
        });
    }

    /// What a side without a player does. Good enough to be beaten by whoever thinks.
    pub fn choose(&mut self, side: usize) -> Move {
        let mut best = (0, Move::Wait);
        for step in [Move::Use(0), Move::Use(1), Move::Use(2), Move::Swap] {
            if self.allows(side, step).is_err() {
                continue;
            }
            let (own, foe) = (self.teams[side].front(), self.teams[1 - side].front());
            let hurt = own.most - own.life;
            let value = match step {
                Move::Use(n) => {
                    let power = own.powers[n];
                    let guarded = power.blockable() && foe.has(Blocking)
                        || power.dodgeable() && (foe.has(Dodging) || foe.has(Slippery))
                        || [Bouncy, Soaking, Claws].iter().any(|w| foe.has(*w));
                    let hits = self.worth(side, power, power.element, power.hits);
                    match power.does {
                        _ if power.strikes() && guarded => 2,
                        _ if power.strikes() && hits >= foe.life => 100,
                        Does::Heal(n) if hurt >= n => 12 + hurt / 4,
                        Does::Mend(..) | Does::Tongue if hurt >= 30 => 12 + hurt / 4,
                        Does::Heal(_) | Does::Mend(..) | Does::Tongue => 1,
                        Does::Hurl | Does::Radiation | Does::Cookies => 3,
                        _ if power.strikes() => hits.max(8) + 4,
                        _ => 14,
                    }
                }
                _ if own.life * 4 < own.most && self.teams[side].back().life > 40 => 15,
                _ => 1,
            };
            let value = value * (60 + self.chance.below(80));
            if value > best.0 {
                best = (value, step);
            }
        }
        best.1
    }
}

#[cfg(test)]
mod tests {
    use super::super::powers::POWERS;
    use super::*;

    const POUNCE: u16 = 1742;
    const WALLOW: u16 = 878;
    const HAIRBALL: u16 = 2032;
    const STONEFORM: u16 = 3642;
    const HOP: u16 = 2494;

    fn pet(items: [u16; 3]) -> Pet {
        Pet::new("Rex", items).unwrap()
    }
    fn team(items: [u16; 3]) -> Team {
        let pets = [pet(items), pet([POUNCE, WALLOW, HAIRBALL])];
        Team::new("Alpha", pets, 0).unwrap()
    }
    /// The first power of the first side against a pet without protection.
    fn fight(a: [u16; 3], b: [u16; 3]) -> Battle {
        Battle::new([team(a), team(b)], 7)
    }
    fn lives(b: &Battle) -> [i32; 2] {
        [0, 1].map(|side: usize| b.teams[side].front().life)
    }
    const FIRST: [Move; 2] = [Move::Use(0), Move::Wait];
    const WAITS: [Move; 2] = [Move::Wait; 2];

    #[test]
    fn every_power_has_an_item_and_a_line_and_every_fight_ends() {
        assert!(POWERS.windows(2).all(|p| p[0].item < p[1].item));
        assert!(POWERS.iter().all(|p| p.told().len() > 5), "a short line");
        assert!(POWERS.iter().all(|p| p.always() || p.rest > 0));
        let all: Vec<u16> = POWERS.iter().map(|p| p.item).collect();
        let mut chance = Chance(3);
        let mut any = || {
            let first = chance.below(all.len() as i32) as usize;
            let at = |n: usize| all[(first + n * 31) % all.len()];
            pet([at(0), at(1), at(2)])
        };
        let mut won = [0; 3];
        for seed in 0..4000 {
            let mut side = || Team::new("Alpha", [any(), any()], 0).unwrap();
            let mut b = Battle::new([side(), side()], seed);
            while b.end.is_none() {
                let steps = [b.choose(0), b.choose(1)];
                assert!((0..2).all(|side| b.allows(side, steps[side]).is_ok()));
                b.play(steps);
                for p in b.teams.iter().flat_map(|t| &t.pets) {
                    assert!((0..=p.most).contains(&p.life), "{b:?}");
                }
                assert!(b.round() <= LONGEST + 1);
            }
            won[match b.end {
                Some(End::Won(side)) => side,
                _ => 2,
            }] += 1;
        }
        // Neither side has an advantage.
        assert!(won[0] > 1500 && won[1] > 1500, "{won:?}");
    }

    #[test]
    fn elements_beat_each_other_in_a_circle() {
        let hits = |other| {
            let mut b = fight([POUNCE, WALLOW, HAIRBALL], other);
            b.play(FIRST);
            LIFE - b.teams[1].front().life
        };
        // Earth against air, fire and itself.
        assert_eq!(hits([876, 882, 1150]), 11);
        assert_eq!(hits([900, 1576, 4664]), 6);
        assert_eq!(hits([POUNCE, WALLOW, HAIRBALL]), 9);
        for e in Element::ALL {
            assert_ne!(e.beats(), e);
            assert_eq!(e.beats().beats().beats().beats(), e);
        }
    }

    #[test]
    fn a_power_rests_and_protection_comes_before_an_attack() {
        let mut b = fight([POUNCE, WALLOW, HAIRBALL], [STONEFORM, WALLOW, HAIRBALL]);
        // Stoneform blocks for three rounds, this one included, whoever is first.
        b.play([Move::Use(0), Move::Use(0)]);
        assert_eq!(lives(&b), [100, 100]);
        assert_eq!((b.rests(0, 0), b.rests(1, 0)), (1, 4));
        assert!(b.allows(0, Move::Use(0)).is_err());
        b.play([Move::Use(2), Move::Wait]);
        b.play([Move::Use(0), Move::Wait]);
        assert_eq!(lives(&b), [100, 100]);
        b.play(WAITS);
        b.play([Move::Use(0), Move::Wait]);
        assert_eq!(lives(&b), [100, 91]);
    }

    #[test]
    fn a_stun_costs_the_rounds_that_it_says() {
        // Stun Ray, three seconds.
        let mut b = fight([1150, WALLOW, HAIRBALL], [POUNCE, WALLOW, HAIRBALL]);
        b.play(FIRST);
        for _ in 0..2 {
            assert!(b.allows(1, Move::Use(0)).is_err());
            assert!(b.allows(1, Move::Swap).is_ok() && !b.idles(1));
            b.play(WAITS);
        }
        assert!(b.allows(1, Move::Use(0)).is_ok());
        // A frozen one cannot even swap.
        let mut b = fight([1378, WALLOW, HAIRBALL], [POUNCE, WALLOW, HAIRBALL]);
        b.play(FIRST);
        assert!(b.idles(1));
        b.play(WAITS);
        assert!(!b.idles(1));
    }

    #[test]
    fn what_lasts_adds_up_to_what_the_line_says() {
        // Fire Breath hits water for 3 less a quarter, then burns for 12.
        let mut b = fight([900, WALLOW, HAIRBALL], [1394, WALLOW, HAIRBALL]);
        b.play(FIRST);
        for _ in 0..4 {
            b.play(WAITS);
        }
        assert_eq!(lives(&b), [100, 100 - 2 - 12]);
        // Swapping out ends it.
        let mut b = fight([900, WALLOW, HAIRBALL], [1394, WALLOW, HAIRBALL]);
        b.play(FIRST);
        b.play([Move::Wait, Move::Swap]);
        let burnt = b.teams[1].back().life;
        b.play(WAITS);
        assert_eq!((burnt, b.teams[1].back().life), (92, 92));
        // Regrowth heals four a second for ten.
        let hurt = pet([3166, WALLOW, HAIRBALL]).hurt_by(60);
        let other = pet([POUNCE, WALLOW, HAIRBALL]);
        let own = Team::new("Alpha", [hurt, other], 0).unwrap();
        let mut b = Battle::new([own, team([POUNCE, WALLOW, HAIRBALL])], 1);
        b.play(FIRST);
        for _ in 0..9 {
            b.play(WAITS);
        }
        assert_eq!(lives(&b)[0], 80);
    }

    #[test]
    fn doom_needs_a_swap_and_the_dead_rise() {
        // Doom needs twenty seconds.
        let doom = POWERS.iter().find(|p| p.name == "Doom").unwrap().item;
        let mut b = fight([doom, WALLOW, HAIRBALL], [POUNCE, WALLOW, HAIRBALL]);
        let mut spared = b.clone();
        b.play(FIRST);
        for _ in 0..9 {
            assert_eq!(b.teams[1].out, 0);
            b.play(WAITS);
        }
        assert_eq!((b.teams[1].out, b.teams[1].back().life), (1, 0));
        spared.play(FIRST);
        spared.play([Move::Wait, Move::Swap]);
        for _ in 0..12 {
            spared.play(WAITS);
        }
        assert_eq!(spared.teams[1].back().life, 100);
        // Dawn of the Dead brings the other one back once.
        let dawn = POWERS.iter().find(|p| p.does == Does::Dawn).unwrap().item;
        let pets = [
            pet([POUNCE, WALLOW, HAIRBALL]).hurt_by(95),
            pet([dawn, WALLOW, HAIRBALL]),
        ];
        let weak = Team::new("Bravo", pets, 0).unwrap();
        let mut b = Battle::new([team([POUNCE, WALLOW, HAIRBALL]), weak], 1);
        b.play(FIRST);
        assert_eq!((b.teams[1].out, b.teams[1].front().life), (0, 30));
    }

    #[test]
    fn giving_up_time_and_exhaustion_decide() {
        let mut b = fight([POUNCE, WALLOW, HAIRBALL], [HOP, WALLOW, HAIRBALL]);
        b.play(FIRST);
        while b.end.is_none() {
            b.play(WAITS);
        }
        assert_eq!((b.end, b.now), (Some(End::Won(0)), LONGEST * ROUND));
        assert!(b.allows(0, Move::Wait).is_err());
        let mut b = fight([POUNCE, WALLOW, HAIRBALL], [HOP, WALLOW, HAIRBALL]);
        b.give_up(0);
        assert_eq!(b.end, Some(End::Won(1)));
        let out = || pet([POUNCE, WALLOW, HAIRBALL]).hurt_by(500);
        assert!(Team::new("Alpha", [out(), out()], 0).is_none());
        let one = Team::new("Alpha", [out(), pet([POUNCE, WALLOW, HAIRBALL])], 0);
        assert_eq!(one.unwrap().out, 1);
        assert!(Pet::new("Rex", [POUNCE, WALLOW, 2]).is_none());
        assert_eq!(pet([1350, WALLOW, HAIRBALL]).most, 130);
    }
}
