//! Events with a beginning and an end: what they change while they run, what players do for
//! them, and what is left when they are over. All of it follows from the record and the time,
//! so a server that was off when an event ended closes it just the same.
use crate::base::{AccountId, ComfortError, ComfortResult, DefId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const DAY_MS: u64 = 86_400_000;
/// Events that are not over yet.
pub const MAX_OPEN: usize = 16;
/// Results that are kept.
pub const MAX_RESULTS: usize = 24;
/// How long a reward waits for its player.
pub const CLAIM_MS: u64 = 14 * DAY_MS;
/// Before the end, when everyone is reminded.
pub const LAST_CALL_MS: u64 = 10 * 60_000;
/// The longest an event may take.
pub const MAX_LENGTH_MS: u64 = 60 * DAY_MS;
/// Places that are listed in the results.
pub const LISTED: usize = 10;

/// What a player can do for an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Work {
    Break,
    Harvest,
    Fish,
    Cook,
}
impl Work {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Break => "Break blocks",
            Self::Harvest => "Harvest ripe trees",
            Self::Fish => "Catch fish",
            Self::Cook => "Cook meals",
        }
    }
}

/// One version of what an event is about. It never changes: a correction is a new version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    pub id: DefId,
    pub version: u32,
    pub name: String,
    pub about: String,
    pub goals: BTreeMap<Work, u32>,
    /// For everyone who reached all goals.
    pub gems: u64,
    /// On top of that, for the first places among them.
    #[serde(default)]
    pub places: Vec<u64>,
    /// Experience while it runs, in percent.
    #[serde(default = "normal")]
    pub experience: u16,
    /// The weather of every world while it runs: the item number of a weather machine.
    #[serde(default)]
    pub weather: Option<u32>,
}
const fn normal() -> u16 {
    100
}

impl Pack {
    /// Whether it can be used on this server. `weather` tells which machines there are.
    pub fn check(&self, weather: impl Fn(u32) -> bool) -> ComfortResult<()> {
        let plain = |s: &str, max: usize| {
            !s.trim().is_empty() && s.len() <= max && !s.contains(['`', '|', '\n', '\r'])
        };
        let problem = if self.version == 0 {
            "versions begin with 1"
        } else if !plain(&self.name, 40) || !plain(&self.about, 200) {
            "name or text is empty, too long or has special characters"
        } else if self.goals.is_empty() || self.goals.values().any(|n| !(1..=100_000).contains(n)) {
            "it needs goals from 1 to 100000"
        } else if self.gems > 1_000 || self.places.len() > 10 {
            "at most 1000 gems for everyone, and ten places"
        } else if self.places.iter().any(|g| *g > 5_000)
            || self.places.windows(2).any(|w| w[0] < w[1])
        {
            "places get at most 5000 gems, and a better one never less"
        } else if !(100..=300).contains(&self.experience) {
            "experience is from 100 to 300 percent"
        } else if self.weather.is_some_and(|w| !weather(w)) {
            "it refers to an unknown weather machine"
        } else {
            return Ok(());
        };
        Err(ComfortError::validation(format!(
            "event pack {} version {}: {problem}",
            self.id, self.version
        )))
    }
}

/// All packs of the server, and nothing that would not work.
#[derive(Clone, Debug, Default)]
pub struct Packs(BTreeMap<(DefId, u32), Pack>);
impl Packs {
    pub fn add(&mut self, pack: Pack, weather: impl Fn(u32) -> bool) -> ComfortResult<()> {
        pack.check(weather)?;
        let key = (pack.id.clone(), pack.version);
        if self.0.contains_key(&key) {
            return Err(ComfortError::conflict(format!(
                "event pack {} has version {} twice",
                key.0, key.1
            )));
        }
        self.0.insert(key, pack);
        Ok(())
    }
    pub fn get(&self, id: &DefId, version: u32) -> Option<&Pack> {
        self.0.get(&(id.clone(), version))
    }
    pub fn all(&self) -> impl Iterator<Item = &Pack> {
        self.0.values()
    }
}

/// What players of a running event have done.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    pub done: BTreeMap<Work, u32>,
    /// When the last goal was reached. Decides the places.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<u64>,
}

/// Which announcement was made last, so that a restart repeats none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Planned,
    Running,
    LastCall,
}

/// An event in the calendar. Its number is never used again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub pack: DefId,
    /// Unix milliseconds. It runs from the first to right before the second.
    pub starts_at: u64,
    pub ends_at: u64,
    /// The higher one decides if two events want different things.
    #[serde(default)]
    pub priority: u8,
    #[serde(default)]
    pub told: Phase,
    #[serde(default)]
    pub scores: BTreeMap<AccountId, Score>,
}
impl Plan {
    pub fn runs(&self, now: u64) -> bool {
        (self.starts_at..self.ends_at).contains(&now)
    }
    fn phase(&self, now: u64) -> Phase {
        match now {
            _ if now < self.starts_at => Phase::Planned,
            _ if now + LAST_CALL_MS < self.ends_at => Phase::Running,
            _ => Phase::LastCall,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prize {
    /// From 1.
    pub place: u32,
    pub gems: u64,
    #[serde(default)]
    pub claimed: bool,
}

/// What is left of an event. Made once, and only the marks of paid rewards change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub name: String,
    pub pack: DefId,
    pub version: u32,
    pub starts_at: u64,
    pub ends_at: u64,
    pub took_part: u32,
    pub prizes: BTreeMap<AccountId, Prize>,
}
impl Outcome {
    pub fn claim_until(&self) -> u64 {
        self.ends_at.saturating_add(CLAIM_MS)
    }
    /// The best places in order.
    pub fn best(&self) -> Vec<(AccountId, &Prize)> {
        let mut all: Vec<_> = self.prizes.iter().map(|(a, p)| (*a, p)).collect();
        all.sort_by_key(|(_, p)| p.place);
        all.truncate(LISTED);
        all
    }
}

/// Something everyone is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Began(u64),
    LastCall(u64),
    Ended(u64),
}

/// Which version of a pack is used, and the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InUse {
    pub version: u32,
    #[serde(default)]
    pub before: Option<u32>,
}

/// Persistent calendar (`kelp-calendar`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Calendar {
    /// Grows with every change that an operator makes.
    pub version: u64,
    /// Number of the last event.
    last: u64,
    /// Minutes that local time is ahead of UTC. Only for reading and writing times: events
    /// are stored in UTC, so changing it moves none of them.
    zone: i16,
    plans: BTreeMap<u64, Plan>,
    outcomes: BTreeMap<u64, Outcome>,
    in_use: BTreeMap<DefId, InUse>,
}

fn unknown() -> ComfortError {
    ComfortError::not_found("there is no such event")
}

impl Calendar {
    pub fn zone(&self) -> i16 {
        self.zone
    }
    pub fn plans(&self) -> &BTreeMap<u64, Plan> {
        &self.plans
    }
    pub fn outcomes(&self) -> &BTreeMap<u64, Outcome> {
        &self.outcomes
    }
    pub fn set_zone(&mut self, minutes: i16) -> ComfortResult<()> {
        if !(-720..=840).contains(&minutes) || minutes % 15 != 0 {
            return Err(ComfortError::validation(
                "zones go from -12:00 to +14:00 in quarters of an hour",
            ));
        }
        self.zone = minutes;
        self.version += 1;
        Ok(())
    }

    /// Puts an event into the calendar and returns its number.
    pub fn plan(
        &mut self,
        packs: &Packs,
        pack: &DefId,
        (starts_at, ends_at): (u64, u64),
        priority: u8,
        now: u64,
    ) -> ComfortResult<u64> {
        if self.current(packs, pack).is_none() {
            return Err(ComfortError::not_found("there is no such event pack"));
        }
        if starts_at >= ends_at || ends_at <= now || ends_at - starts_at > MAX_LENGTH_MS {
            return Err(ComfortError::validation(
                "an event ends in the future, after it began, and takes at most 60 days",
            ));
        }
        if self.plans.len() >= MAX_OPEN {
            return Err(ComfortError::limit_exceeded("the calendar is full"));
        }
        let same = |p: &Plan| p.pack == *pack && p.starts_at < ends_at && starts_at < p.ends_at;
        if self.plans.values().any(same) {
            return Err(ComfortError::conflict(
                "this pack is in use at that time already",
            ));
        }
        self.last += 1;
        self.version += 1;
        let plan = Plan {
            pack: pack.clone(),
            starts_at,
            ends_at,
            priority,
            told: Phase::Planned,
            scores: BTreeMap::new(),
        };
        self.plans.insert(self.last, plan);
        Ok(self.last)
    }
    /// Takes an event out as if it had never been there. Others go on as they are.
    pub fn cancel(&mut self, id: u64) -> ComfortResult<Plan> {
        let plan = self.plans.remove(&id).ok_or_else(unknown)?;
        self.version += 1;
        Ok(plan)
    }

    /// The version of a pack that counts: the one that was chosen, or else the first.
    pub fn current<'a>(&self, packs: &'a Packs, id: &DefId) -> Option<&'a Pack> {
        let chosen = self.in_use.get(id).and_then(|u| packs.get(id, u.version));
        chosen.or_else(|| packs.all().find(|p| p.id == *id))
    }
    /// Uses another version from now on, also for events that run. What players have done for
    /// a goal that both versions have stays counted.
    pub fn use_version(&mut self, packs: &Packs, id: &DefId, version: u32) -> ComfortResult<()> {
        if packs.get(id, version).is_none() {
            return Err(ComfortError::not_found(
                "there is no such version of that pack",
            ));
        }
        let old = self.current(packs, id).map(|p| p.version);
        if old == Some(version) {
            return Err(ComfortError::conflict("that version is in use already"));
        }
        let before = old;
        self.in_use.insert(id.clone(), InUse { version, before });
        self.version += 1;
        Ok(())
    }
    /// Goes back to the version before the last change.
    pub fn roll_back(&mut self, packs: &Packs, id: &DefId) -> ComfortResult<u32> {
        let before = self.in_use.get(id).and_then(|u| u.before);
        let before =
            before.ok_or_else(|| ComfortError::conflict("there is no version to go back to"))?;
        self.use_version(packs, id, before)?;
        Ok(before)
    }

    /// Events that run, the one that decides first: by priority, then the one that began
    /// earlier, then the lower number.
    fn running<'a, 'p>(&'a self, packs: &'p Packs, now: u64) -> Vec<(u64, &'a Plan, &'p Pack)> {
        let runs = self.plans.iter().filter(|(_, p)| p.runs(now));
        let mut all: Vec<_> = runs
            .filter_map(|(id, p)| Some((*id, p, self.current(packs, &p.pack)?)))
            .collect();
        all.sort_by_key(|(id, p, _)| (std::cmp::Reverse(p.priority), p.starts_at, *id));
        all
    }
    /// Experience in percent. Events do not add up: the first that changes it decides.
    pub fn experience(&self, packs: &Packs, now: u64) -> u16 {
        let all = self.running(packs, now);
        let mut changed = all.iter().map(|(_, _, p)| p.experience);
        changed.find(|e| *e != normal()).unwrap_or(normal())
    }
    /// The weather machine whose weather is everywhere, if there is one.
    pub fn weather(&self, packs: &Packs, now: u64) -> Option<u32> {
        let all = self.running(packs, now);
        all.iter().find_map(|(_, _, p)| p.weather)
    }

    /// Counts for every event that runs. Returns those whose goals the player has now reached.
    pub fn did(&mut self, packs: &Packs, by: AccountId, work: Work, now: u64) -> (bool, Vec<u64>) {
        let wanted: Vec<_> = self.running(packs, now);
        let wanted: Vec<_> = wanted
            .into_iter()
            .filter(|(_, _, pack)| pack.goals.contains_key(&work))
            .map(|(id, _, pack)| (id, pack))
            .collect();
        let (mut changed, mut reached) = (false, Vec::new());
        for (id, pack) in wanted {
            let Some(plan) = self.plans.get_mut(&id) else {
                continue;
            };
            let score = plan.scores.entry(by).or_default();
            let before = complete(pack, score);
            let done = score.done.entry(work).or_default();
            if *done < pack.goals[&work] {
                *done += 1;
                changed = true;
            }
            if !before && complete(pack, score) {
                score.finished = Some(now);
                reached.push(id);
                changed = true;
            }
        }
        (changed, reached)
    }

    /// Everything that is due by now, once. Closes events that are over, also those that
    /// ended or even began while the server was off.
    pub fn step(&mut self, packs: &Packs, now: u64) -> Vec<News> {
        let mut news = Vec::new();
        let over: Vec<u64> = self
            .plans
            .iter()
            .filter(|(_, p)| p.ends_at <= now)
            .map(|(id, _)| *id)
            .collect();
        for id in over {
            let Some(plan) = self.plans.remove(&id) else {
                continue;
            };
            let Some(pack) = self.current(packs, &plan.pack) else {
                // Its files are gone. It waits for them, so that nobody loses a reward.
                self.plans.insert(id, plan);
                continue;
            };
            self.outcomes.insert(id, close(&plan, pack));
            news.push(News::Ended(id));
        }
        for (id, plan) in self.plans.iter_mut().filter(|(_, p)| p.runs(now)) {
            let phase = plan.phase(now);
            if phase > plan.told {
                plan.told = phase;
                news.push(match phase {
                    Phase::LastCall => News::LastCall(*id),
                    _ => News::Began(*id),
                });
            }
        }
        while self.outcomes.len() > MAX_RESULTS {
            self.outcomes.pop_first();
        }
        news
    }

    /// What a player can take now: the numbers of events, and the gems.
    pub fn waiting(&self, account: AccountId, now: u64) -> Vec<(u64, u64)> {
        let all = self.outcomes.iter();
        all.filter(|(_, o)| now < o.claim_until())
            .filter_map(|(id, o)| {
                let prize = o.prizes.get(&account)?;
                (!prize.claimed && prize.gems > 0).then_some((*id, prize.gems))
            })
            .collect()
    }
    pub fn claimable(&self, id: u64, account: AccountId, now: u64) -> ComfortResult<u64> {
        if self.plans.contains_key(&id) {
            return Err(ComfortError::conflict(
                "rewards can be taken when the event is over",
            ));
        }
        let outcome = self.outcomes.get(&id).ok_or_else(unknown)?;
        let prize = outcome
            .prizes
            .get(&account)
            .filter(|p| p.gems > 0)
            .ok_or_else(|| ComfortError::forbidden("there is no reward for you in this event"))?;
        if prize.claimed {
            return Err(ComfortError::conflict("you have taken this reward already"));
        }
        if now >= outcome.claim_until() {
            return Err(ComfortError::conflict("it is too late to take this reward"));
        }
        Ok(prize.gems)
    }
    pub fn mark_claimed(&mut self, id: u64, account: AccountId) -> bool {
        let outcome = self.outcomes.get_mut(&id);
        let prize = outcome.and_then(|o| o.prizes.get_mut(&account));
        prize.is_some_and(|p| !std::mem::replace(&mut p.claimed, true))
    }

    /// For a record that was read from somewhere.
    pub fn check(&self) -> ComfortResult<()> {
        let numbers: BTreeSet<_> = self.plans.keys().chain(self.outcomes.keys()).collect();
        let good = numbers.len() == self.plans.len() + self.outcomes.len()
            && numbers.iter().all(|id| **id >= 1 && **id <= self.last)
            && self.plans.len() <= MAX_OPEN
            && self.plans.values().all(|p| p.starts_at < p.ends_at)
            && (-720..=840).contains(&self.zone);
        good.then_some(())
            .ok_or_else(|| ComfortError::storage("the calendar does not fit together"))
    }
}

fn complete(pack: &Pack, score: &Score) -> bool {
    let done = |w: &Work| score.done.get(w).copied().unwrap_or(0);
    pack.goals.iter().all(|(work, of)| done(work) >= *of)
}

/// The result depends on nothing but the plan and the pack.
fn close(plan: &Plan, pack: &Pack) -> Outcome {
    let done = plan.scores.iter().filter(|(_, s)| complete(pack, s));
    let mut order: Vec<_> = done
        .map(|(a, s)| (s.finished.unwrap_or(plan.ends_at), *a))
        .collect();
    order.sort();
    let prizes = order.iter().enumerate().map(|(i, (_, account))| {
        let gems = pack.gems + pack.places.get(i).copied().unwrap_or(0);
        let place = i as u32 + 1;
        let claimed = false;
        (
            *account,
            Prize {
                place,
                gems,
                claimed,
            },
        )
    });
    Outcome {
        name: pack.name.clone(),
        pack: pack.id.clone(),
        version: pack.version,
        starts_at: plan.starts_at,
        ends_at: plan.ends_at,
        took_part: plan.scores.len() as u32,
        prizes: prizes.collect(),
    }
}

/// `2027-01-31 18:00` in a zone, as Unix milliseconds.
pub fn read_time(text: &str, zone: i16) -> ComfortResult<u64> {
    let wrong = || ComfortError::validation("write times like 2027-01-31 18:00");
    let (date, time) = text.trim().split_once([' ', 'T']).ok_or_else(wrong)?;
    let numbers = |s: &str, by: char| -> Option<Vec<i64>> {
        let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
        s.split(by)
            .map(|p| digits(p).then(|| p.parse().ok()).flatten())
            .collect()
    };
    let (Some(date), Some(time)) = (numbers(date, '-'), numbers(time, ':')) else {
        return Err(wrong());
    };
    let ([year, month, day], [hour, minute]) = (&date[..], &time[..]) else {
        return Err(wrong());
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return Err(wrong()),
    };
    if !(2020..=2100).contains(year)
        || !(1..=days).contains(day)
        || !(0..24).contains(hour)
        || !(0..60).contains(minute)
    {
        return Err(wrong());
    }
    // Days since 1970, with years that begin in March so that leap days come last.
    let (y, m) = match month {
        1 | 2 => (year - 1, month + 9),
        _ => (*year, month - 3),
    };
    let of_era = y.rem_euclid(400);
    let days = y.div_euclid(400) * 146_097 + of_era * 365 + of_era / 4 - of_era / 100
        + (153 * m + 2) / 5
        + day
        - 1
        - 719_468;
    let minutes = days * 1_440 + hour * 60 + minute - i64::from(zone);
    u64::try_from(minutes * 60_000).map_err(|_| wrong())
}
/// The same way back. The zone is not written.
pub fn write_time(ms: u64, zone: i16) -> String {
    let minutes = (ms / 60_000) as i64 + i64::from(zone);
    let (days, rest) = (minutes.div_euclid(1_440), minutes.rem_euclid(1_440));
    let z = days + 719_468;
    let (era, of_era) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let y = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * y + y / 4 - y / 100);
    let m = (5 * of_year + 2) / 153;
    let day = of_year - (153 * m + 2) / 5 + 1;
    let month = if m < 10 { m + 3 } else { m - 9 };
    let year = y + era * 400 + i64::from(month <= 2);
    format!(
        "{year}-{month:02}-{day:02} {:02}:{:02}",
        rest / 60,
        rest % 60
    )
}
/// `UTC+07:00`
pub fn write_zone(zone: i16) -> String {
    let sign = if zone < 0 { '-' } else { '+' };
    let z = zone.unsigned_abs();
    format!("UTC{sign}{:02}:{:02}", z / 60, z % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(id: &str, version: u32, f: impl FnOnce(&mut Pack)) -> Pack {
        let mut p = Pack {
            id: DefId::parse(id).unwrap(),
            version,
            name: format!("{id} {version}"),
            about: "About".into(),
            goals: BTreeMap::from([(Work::Break, 2)]),
            gems: 10,
            places: vec![50, 20],
            experience: 100,
            weather: None,
        };
        f(&mut p);
        p
    }
    fn packs() -> Packs {
        let mut all = Packs::default();
        for p in [
            pack("fair", 1, |p| p.experience = 150),
            pack("fair", 2, |p| {
                p.goals.insert(Work::Harvest, 1);
            }),
            pack("storm", 1, |p| (p.experience, p.weather) = (200, Some(934))),
            pack("frost", 1, |p| p.weather = Some(946)),
        ] {
            all.add(p, |_| true).unwrap();
        }
        all
    }
    fn id(s: &str) -> DefId {
        DefId::parse(s).unwrap()
    }
    fn who(n: u64) -> AccountId {
        AccountId::new(n).unwrap()
    }

    #[test]
    fn an_event_begins_at_its_first_and_ends_before_its_last_moment() {
        let (packs, mut c) = (packs(), Calendar::default());
        let n = c.plan(&packs, &id("fair"), (1_000, 2_000), 0, 0).unwrap();
        for (now, runs) in [(999, false), (1_000, true), (1_999, true), (2_000, false)] {
            assert_eq!(c.plans()[&n].runs(now), runs, "at {now}");
            assert_eq!(c.experience(&packs, now), if runs { 150 } else { 100 });
            assert_eq!(c.did(&packs, who(1), Work::Break, now).0, runs, "at {now}");
        }
        assert!(c.plan(&packs, &id("fair"), (1_999, 3_000), 0, 0).is_err());
        let next = c.plan(&packs, &id("fair"), (2_000, 3_000), 0, 0).unwrap();
        c.cancel(next).unwrap();
        let after = c.plan(&packs, &id("fair"), (2_000, 3_000), 0, 0).unwrap();
        assert!(after > next, "numbers are not used again");
        c.check().unwrap();
    }

    #[test]
    fn events_at_the_same_time_have_one_order_and_end_alone() {
        let (packs, mut c) = (packs(), Calendar::default());
        let fair = c.plan(&packs, &id("fair"), (10, 100), 5, 0).unwrap();
        let storm = c.plan(&packs, &id("storm"), (20, 90), 5, 0).unwrap();
        let frost = c.plan(&packs, &id("frost"), (0, 200), 1, 0).unwrap();
        // The same priority: the older one decides. The weather is another question.
        assert_eq!(c.experience(&packs, 50), 150);
        assert_eq!(c.weather(&packs, 50), Some(934));
        c.did(&packs, who(1), Work::Break, 50);
        let score = |c: &Calendar, n| c.plans()[&n].scores[&who(1)].done[&Work::Break];
        assert_eq!(
            (score(&c, fair), score(&c, storm), score(&c, frost)),
            (1, 1, 1)
        );
        c.cancel(storm).unwrap();
        assert_eq!(
            (c.experience(&packs, 50), c.weather(&packs, 50)),
            (150, Some(946))
        );
        assert_eq!((score(&c, fair), score(&c, frost)), (1, 1));
        c.cancel(fair).unwrap();
        assert_eq!(
            (c.experience(&packs, 50), c.weather(&packs, 50)),
            (100, Some(946))
        );
    }

    #[test]
    fn a_new_version_can_be_taken_back_without_losing_counts() {
        let (packs, mut c) = (packs(), Calendar::default());
        let fair = id("fair");
        let n = c.plan(&packs, &fair, (0, 100), 0, 0).unwrap();
        c.did(&packs, who(1), Work::Break, 1);
        assert_eq!(c.did(&packs, who(1), Work::Break, 2).1, [n]);
        assert!(c.use_version(&packs, &fair, 3).is_err());
        assert!(c.roll_back(&packs, &fair).is_err());
        c.use_version(&packs, &fair, 2).unwrap();
        let prizes = |c: &Calendar| {
            let mut c = c.clone();
            c.step(&packs, 100);
            c.outcomes()[&n].prizes.len()
        };
        assert_eq!(prizes(&c), 0, "one goal more");
        let mut back = c.clone();
        assert_eq!(back.roll_back(&packs, &fair).unwrap(), 1);
        assert_eq!(back.current(&packs, &fair).unwrap().version, 1);
        assert_eq!(back.plans()[&n].scores[&who(1)].finished, Some(2));
        assert_eq!(prizes(&back), 1);
        assert_eq!(c.did(&packs, who(1), Work::Harvest, 3).1, [n]);
        assert_eq!(prizes(&c), 1);
        // References are checked before anything can be used.
        let mut all = Packs::default();
        let bad = pack("frost", 2, |p| p.weather = Some(7));
        assert!(all.add(bad, |w| w == 934).is_err() && all.all().count() == 0);
        assert!(all
            .add(pack("x", 1, |p| p.goals.clear()), |_| true)
            .is_err());
        assert!(all
            .add(pack("x", 1, |p| p.places = vec![1, 2]), |_| true)
            .is_err());
    }

    #[test]
    fn an_event_that_ended_while_the_server_was_off_is_closed_once() {
        let (packs, mut c) = (packs(), Calendar::default());
        let n = c.plan(&packs, &id("fair"), (0, 1_000), 0, 0).unwrap();
        assert_eq!(c.step(&packs, 0), [News::LastCall(n)], "it is short");
        for (player, now) in [
            (3, 10),
            (1, 20),
            (2, 20),
            (3, 30),
            (2, 40),
            (1, 40),
            (4, 50),
        ] {
            c.did(&packs, who(player), Work::Break, now);
        }
        let stored = serde_json::to_vec(&c).unwrap();
        let mut results = Vec::new();
        for now in [1_000, 50_000_000] {
            let mut c: Calendar = serde_json::from_slice(&stored).unwrap();
            assert_eq!(c.step(&packs, now), [News::Ended(n)]);
            assert_eq!(c.step(&packs, now + 1), []);
            results.push(c.outcomes().clone());
            // The first to finish, then the lower number. The fourth has done too little.
            let gems = |a| c.claimable(n, who(a), now).ok();
            assert_eq!([3, 1, 2, 4].map(gems), [Some(60), Some(30), Some(10), None]);
            assert!(c.mark_claimed(n, who(3)) && !c.mark_claimed(n, who(3)));
            assert!(c.claimable(n, who(3), now).is_err());
            assert!(c.claimable(n, who(1), 1_000 + CLAIM_MS - 1).is_ok());
            assert!(c.claimable(n, who(1), 1_000 + CLAIM_MS).is_err());
        }
        assert_eq!(results[0], results[1], "whenever it is closed");
    }

    #[test]
    fn announcements_are_made_once_also_after_a_restart() {
        let (packs, mut c) = (packs(), Calendar::default());
        let end = 10 * LAST_CALL_MS;
        let n = c.plan(&packs, &id("fair"), (100, end), 0, 0).unwrap();
        assert_eq!(c.step(&packs, 99), []);
        assert_eq!(c.step(&packs, 100), [News::Began(n)]);
        let mut c: Calendar = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
        assert_eq!(c.step(&packs, 101), []);
        assert_eq!(c.step(&packs, end - LAST_CALL_MS), [News::LastCall(n)]);
        assert_eq!(c.step(&packs, end - 1), []);
        assert_eq!(c.step(&packs, end), [News::Ended(n)]);
    }

    #[test]
    fn times_are_read_and_written_in_the_zone() {
        assert_eq!(read_time("1970-01-01 00:00", 0).ok(), None);
        assert_eq!(read_time("2027-01-01 00:00", 0).unwrap(), 1_798_761_600_000);
        assert_eq!(
            read_time("2027-01-01 07:00", 420).unwrap(),
            1_798_761_600_000
        );
        assert_eq!(write_time(1_798_761_600_000, 420), "2027-01-01 07:00");
        assert_eq!(write_time(1_798_761_600_000, -30), "2026-12-31 23:30");
        for text in ["2028-02-29 23:59", "2100-02-28 00:00", "2027-12-31 12:30"] {
            assert_eq!(write_time(read_time(text, -210).unwrap(), -210), text);
        }
        for bad in [
            "2027-02-29 00:00",
            "2100-02-29 00:00",
            "2027-13-01 00:00",
            "2027-01-01 24:00",
            "2027-01-01",
            "now",
            "2027-01-01 1:+5",
            "",
        ] {
            assert!(read_time(bad, 0).is_err(), "{bad}");
        }
        assert_eq!(
            (write_zone(420), write_zone(-210)),
            ("UTC+07:00".into(), "UTC-03:30".into())
        );
        let mut c = Calendar::default();
        assert!(c.set_zone(421).is_err() && c.set_zone(900).is_err() && c.set_zone(420).is_ok());
    }
}
