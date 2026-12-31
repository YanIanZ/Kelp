//! Events: what the calendar says is brought to players here, and what they do to the calendar.
use super::hub::{command, group, say, small, Ask, Definitions, Reply};
use super::ledger::rewards::Reward;
use super::menus::{Place, Sheet};
use super::missions::Deed;
use super::questions::Names;
use super::sky::Air;
use super::tools::{Change, Unconfirmed};
use super::*;
use crate::base::{DefId, PermissionId};
use crate::commands::Argument;
use crate::dialogs::Tone;
use crate::events::{
    read_time, write_time, write_zone, Calendar, News, Outcome, Pack, Packs, Phase, Plan, Work,
    CLAIM_MS,
};
use crate::logon;
use crate::text::{RichText, TextColor};

/// Whoever may change the calendar.
pub(super) const PLAN: &str = "event.plan";
/// How long counts may wait. A crash loses at most this much of them, and never a reward.
const KEEP: Duration = Duration::from_secs(5);
const HOUR_MS: u64 = 3_600_000;
const FIST: u32 = 18;
/// Files of the directory with packs, and the size of one.
const MOST_FILES: usize = 64;
const LARGEST: u64 = 16 * 1024;

const OWN: [&str; 3] = [
    include_str!("events/harvest-week-1.json"),
    include_str!("events/harvest-week-2.json"),
    include_str!("events/rain-watch-1.json"),
];

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    Plan {
        pack: String,
        hours: u32,
        priority: u8,
        start: String,
    },
    Cancel(u64),
    Zone(String),
    Use(String, u32),
    Back(String),
    Claim(u64),
}

fn weather(raw: u32) -> bool {
    blocks::weather(raw).is_some()
}
fn read(text: &str) -> ComfortResult<Pack> {
    serde_json::from_str(text).map_err(|e| ComfortError::config(format!("event pack: {e}")))
}
/// Kelp's own packs, and those in the directory that `KELP_EVENT_PACKS` names. A pack that
/// cannot work here is an error, except for own ones that need the item file of the client.
pub(super) fn packs() -> ComfortResult<Packs> {
    let mut all = Packs::default();
    for text in OWN {
        let pack = read(text)?;
        let (id, version) = (pack.id.clone(), pack.version);
        if pack.weather.is_some_and(|w| !weather(w)) {
            eprintln!("qa event pack {id} version {version} is left out, its weather is unknown");
            continue;
        }
        all.add(pack, weather)?;
    }
    let Some(dir) = std::env::var_os("KELP_EVENT_PACKS") else {
        return Ok(all);
    };
    let bad = |e: io::Error| ComfortError::config(format!("KELP_EVENT_PACKS: {e}"));
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(bad)? {
        let path = entry.map_err(bad)?.path();
        if path.extension().is_some_and(|e| e == "json") {
            files.push(path);
        }
    }
    files.sort();
    if files.len() > MOST_FILES {
        return Err(ComfortError::config("KELP_EVENT_PACKS has too many files"));
    }
    for path in files {
        let meta = std::fs::symlink_metadata(&path).map_err(bad)?;
        if !meta.is_file() || meta.len() > LARGEST {
            let text = "KELP_EVENT_PACKS has to hold small files";
            return Err(ComfortError::config(text));
        }
        all.add(
            read(&std::fs::read_to_string(&path).map_err(bad)?)?,
            weather,
        )?;
    }
    Ok(all)
}

/// `+07:00`, `-3:30` or `7`.
fn read_zone(text: &str) -> ComfortResult<i16> {
    let wrong = || ComfortError::validation("write zones like +07:00");
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let (hours, minutes) = rest.split_once(':').unwrap_or((rest, "0"));
    let number = |s: &str| -> ComfortResult<i16> {
        let good = (1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
        good.then(|| s.parse().ok()).flatten().ok_or_else(wrong)
    };
    let minutes = Some(number(minutes)?)
        .filter(|m| *m < 60)
        .ok_or_else(wrong)?;
    Ok(sign * (number(hours)? * 60 + minutes))
}

pub(super) fn commands() -> [Definitions; 2] {
    let number = || Argument::integer("number", 1, i64::from(u32::MAX));
    let id = |c: &crate::commands::Call| c.integer("number").map(|n| n.unsigned_abs());
    let staff = |c: Definitions| c.requires(PermissionId::parse(PLAN).expect("valid permission"));
    let parts = vec![
        command(
            "show",
            "What an event is about, and how far you are",
            [number()],
            move |c| Ok(Ask::Show(Place::Event(id(c)?))),
        ),
        command(
            "claim",
            "Take your reward for an event",
            [number()],
            move |c| Ok(Ask::Event(Act::Claim(id(c)?))),
        ),
        staff(command(
            "plan",
            "Put an event into the calendar",
            [
                Argument::word("pack"),
                Argument::integer("hours", 1, 60 * 24),
                Argument::integer("priority", 0, 100),
                Argument::text("start").optional(),
            ],
            move |c| {
                Ok(Ask::Event(Act::Plan {
                    pack: c.text("pack")?.into(),
                    hours: small(c, "hours")?,
                    priority: small(c, "priority")?,
                    start: c.text("start").unwrap_or("now").into(),
                }))
            },
        )),
        staff(command(
            "cancel",
            "Take an event out of the calendar",
            [number()],
            move |c| Ok(Ask::Event(Act::Cancel(id(c)?))),
        )),
        staff(command(
            "zone",
            "The time zone of the calendar, such as +07:00",
            [Argument::word("zone")],
            |c| Ok(Ask::Event(Act::Zone(c.text("zone")?.into()))),
        )),
        staff(command(
            "use",
            "Use another version of an event pack",
            [
                Argument::word("pack"),
                Argument::integer("version", 1, 100_000),
            ],
            move |c| {
                let version = small(c, "version")?;
                Ok(Ask::Event(Act::Use(c.text("pack")?.into(), version)))
            },
        )),
        staff(command(
            "back",
            "Go back to the version before",
            [Argument::word("pack")],
            |c| Ok(Ask::Event(Act::Back(c.text("pack")?.into()))),
        )),
    ];
    let event = group("event", "One event of the calendar", parts);
    let events = command("events", "What goes on, and what comes", [], |_| {
        Ok(Ask::Show(Place::Events(0)))
    });
    [events, event]
}

/// `2 h 5 min`
fn span(ms: u64) -> String {
    let minutes = ms.div_ceil(60_000);
    match (minutes / 1_440, minutes / 60 % 24, minutes % 60) {
        (0, 0, m) => format!("{m} min"),
        (0, h, m) => format!("{h} h {m} min"),
        (d, h, _) => format!("{d} d {h} h"),
    }
}

/// What it gives: to everyone who is done, and to the first.
fn prizes(pack: &Pack) -> String {
    let mut text = format!("{} gems for everyone who reaches all goals.", pack.gems);
    let more: Vec<_> = pack.places.iter().map(u64::to_string).collect();
    match &more[..] {
        [] => {}
        [one] => text += &format!(" The first to do so gets {one} more."),
        all => {
            text += &format!(" The first {} get more: {}.", all.len(), all.join(", "));
        }
    }
    text
}

fn list(c: &Calendar, packs: &Packs, page: usize, now: u64) -> ComfortResult<Sheet> {
    let zone = c.zone();
    let mut rows = Vec::new();
    let mut open: Vec<_> = c.plans().iter().collect();
    open.sort_by_key(|(id, p)| (p.starts_at, **id));
    for (id, plan) in open {
        let Some(pack) = c.current(packs, &plan.pack) else {
            continue;
        };
        let when = match plan.runs(now) {
            true => format!("runs, {} left", span(plan.ends_at.saturating_sub(now))),
            false if now < plan.starts_at => format!("from {}", write_time(plan.starts_at, zone)),
            false => "is being closed".into(),
        };
        rows.push((*id, format!("{}: {when}", pack.name)));
    }
    for (id, o) in c.outcomes().iter().rev() {
        rows.push((
            *id,
            format!("{}: over since {}", o.name, write_time(o.ends_at, zone)),
        ));
    }
    Ok(Sheet::new("events", "Events", FIST)?
        .text(format!("Times are {}.", write_zone(zone)))
        .when(rows.is_empty(), |s| s.text("Nothing is planned."))
        .rows(&rows, page, Place::Events, |(id, label)| {
            (label.clone(), Some(menus::Step::Go(Place::Event(*id))))
        })
        .back(Place::Missions))
}

fn plan_page(
    (id, plan, pack): (u64, &Plan, &Pack),
    c: &Calendar,
    packs: &Packs,
    account: AccountId,
    now: u64,
) -> ComfortResult<Sheet> {
    let zone = c.zone();
    let mut s = Sheet::new("event", &pack.name, FIST)?
        .text(pack.about.as_str())
        .text(format!(
            "From {} until {}, {}. Event #{id}.",
            write_time(plan.starts_at, zone),
            write_time(plan.ends_at, zone),
            write_zone(zone)
        ))
        .text(match plan.runs(now) {
            true => format!("{} left.", span(plan.ends_at.saturating_sub(now))),
            false if now < plan.starts_at => "It has not begun yet.".into(),
            false => "It is over and is being closed.".into(),
        })
        .space()
        .text("Everyone takes part, without signing up. What counts is done while it runs.");
    let score = plan.scores.get(&account);
    for (work, of) in &pack.goals {
        let done = score.and_then(|s| s.done.get(work)).copied().unwrap_or(0);
        let color = match done >= *of {
            true => TextColor::Green,
            false => TextColor::White,
        };
        let line = format!("{}: {} of {of}", work.label(), done.min(*of));
        s = s.text(RichText::default().colored(line, color));
    }
    if pack.experience != 100 {
        let own = match plan.runs(now) && c.experience(packs, now) != pack.experience {
            true => " Another event decides at the moment.",
            false => "",
        };
        s = s.text(format!("Experience: {} percent.{own}", pack.experience));
    }
    Ok(s.space()
        .text(prizes(pack))
        .text(format!(
            "Rewards can be taken for {} days once it is over.",
            CLAIM_MS / (24 * HOUR_MS)
        ))
        .back(Place::Events(0)))
}

fn outcome_page(
    (id, o): (u64, &Outcome),
    c: &Calendar,
    names: &Names,
    account: AccountId,
    now: u64,
) -> ComfortResult<Sheet> {
    let zone = c.zone();
    let s = Sheet::new("eventresult", &format!("{}: results", o.name), FIST)?
        .text(format!(
            "From {} until {}, {}. Event #{id}.",
            write_time(o.starts_at, zone),
            write_time(o.ends_at, zone),
            write_zone(zone)
        ))
        .text(format!(
            "{} took part, {} reached all goals.",
            o.took_part,
            o.prizes.len()
        ))
        .space();
    let s = o.best().into_iter().fold(s, |s, (who, prize)| {
        let own = if who == account { " (you)" } else { "" };
        s.text(format!(
            "#{} {}{own}: {} gems",
            prize.place,
            names.show(who),
            prize.gems
        ))
    });
    let s = s.space();
    let until = write_time(o.claim_until(), zone);
    let s = match o.prizes.get(&account) {
        None => s.text("There is no reward for you in this event."),
        Some(p) if p.claimed => s.text(format!(
            "You were #{} and have your {} gems.",
            p.place, p.gems
        )),
        Some(p) if now >= o.claim_until() => s.text(format!(
            "You were #{}. The time to take the reward is over.",
            p.place
        )),
        Some(p) => s
            .text(format!(
                "You were #{}. Take your reward until {until}.",
                p.place
            ))
            .types(
                "claim",
                &format!("Take {} gems", p.gems),
                Tone::Primary,
                format!("/event claim {id}"),
            ),
    };
    Ok(s.back(Place::Events(0)))
}

impl Connections {
    pub(super) fn events_page(&self, page: usize, now: u64) -> ComfortResult<Sheet> {
        list(&self.hub.calendar, &self.hub.packs, page, now)
    }
    pub(super) fn event_page(
        &self,
        names: &Names,
        account: AccountId,
        id: u64,
        now: u64,
    ) -> ComfortResult<Sheet> {
        let (c, packs) = (&self.hub.calendar, &self.hub.packs);
        if let Some(o) = c.outcomes().get(&id) {
            return outcome_page((id, o), c, names, account, now);
        }
        let plan = c.plans().get(&id);
        let found = plan.and_then(|p| Some((id, p, c.current(packs, &p.pack)?)));
        let found = found.ok_or_else(|| ComfortError::not_found("there is no such event"))?;
        plan_page(found, c, packs, account, now)
    }

    /// Stores the calendar soon, or at once after something that matters.
    fn keep_calendar(&mut self, wait: Duration) {
        let due = Instant::now() + wait;
        let old = self.hub.calendar_due.get_or_insert(due);
        *old = due.min(*old);
    }

    /// Counts something that is stored for the events that run.
    pub(super) fn did_for_events(&mut self, account: AccountId, deed: Deed, now: u64) {
        let work = match deed {
            Deed::Broke(_) => Work::Break,
            Deed::Harvested(_) => Work::Harvest,
            Deed::Caught(_) => Work::Fish,
            Deed::Placed(_) | Deed::Planted(_) | Deed::Bought(..) | Deed::Sold(..) => return,
        };
        let hub = &mut self.hub;
        let (changed, reached) = hub.calendar.did(&hub.packs, account, work, now);
        if changed {
            self.keep_calendar(KEEP);
        }
        for id in reached {
            let text = format!(
                "`2All goals reached:`` {}. Your reward waits for you when the event is over.",
                self.event_name(id)
            );
            self.tell(account, &text);
        }
    }
    fn event_name(&self, id: u64) -> String {
        let (c, packs) = (&self.hub.calendar, &self.hub.packs);
        if let Some(o) = c.outcomes().get(&id) {
            return o.name.clone();
        }
        let plan = c.plans().get(&id);
        let pack = plan.and_then(|p| c.current(packs, &p.pack));
        pack.map_or("an event", |p| &p.name).into()
    }

    /// Experience with what events add to it.
    pub(super) fn with_events(&self, experience: u64, now: u64) -> u64 {
        let percent = self.hub.calendar.experience(&self.hub.packs, now);
        experience.saturating_mul(percent.into()) / 100
    }

    fn event_air(&self, now: u64) -> Option<Air> {
        let raw = self.hub.calendar.weather(&self.hub.packs, now)?;
        blocks::weather(raw).map(|number| Air {
            number,
            ..Air::default()
        })
    }
    /// The weather of a world. An event comes before the machine of the world, which stays
    /// as it is and counts again as soon as the event is over.
    pub(super) async fn air(&self, world: &WorldId, now: u64) -> Air {
        match self.event_air(now) {
            Some(air) => air,
            None => self.ledger.sky(world, now).await,
        }
    }

    /// Begins and ends what is due.
    /// A line for each event that runs now.
    pub(super) fn going_on(&self, now: u64) -> Vec<String> {
        let plans = self.hub.calendar.plans().iter();
        let now_on = plans.filter(|(_, p)| (p.starts_at..p.ends_at).contains(&now));
        now_on
            .map(|(id, p)| {
                format!(
                    "`2{}`` goes on for {}. Type `w/event show {id}`` to see what to do.",
                    self.event_name(*id),
                    span(p.ends_at - now)
                )
            })
            .collect()
    }

    pub(super) async fn events_step(&mut self, state: &EngineState, now: u64) {
        let hub = &mut self.hub;
        let news = hub.calendar.step(&hub.packs, now);
        if !news.is_empty() {
            self.keep_calendar(Duration::ZERO);
        }
        for one in news {
            let text = match one {
                News::Began(id) => format!(
                    "`2{}`` has begun! Type `w/event show {id}`` to see what to do.",
                    self.event_name(id)
                ),
                News::LastCall(id) => {
                    let ends = self
                        .hub
                        .calendar
                        .plans()
                        .get(&id)
                        .map_or(now, |p| p.ends_at);
                    format!(
                        "`2{}`` ends in {}. Type `w/event show {id}`` for more.",
                        self.event_name(id),
                        span(ends.saturating_sub(now))
                    )
                }
                News::Ended(id) => format!(
                    "`2{}`` is over. Type `w/event show {id}`` for the results.",
                    self.event_name(id)
                ),
            };
            for i in (0..LIMIT).filter(|i| self.writers[*i].is_some()) {
                self.hub.push(1 << i, logon::console(&text));
            }
        }
        let number = self.event_air(now).map(|a| a.number);
        if number != self.hub.event_weather {
            self.hub.event_weather = number;
            let worlds: Vec<_> = self.skies.keys().cloned().collect();
            for world in worlds {
                self.show_sky(state, &world, now).await;
            }
        }
    }

    pub(super) async fn act_on_event(
        &mut self,
        account: AccountId,
        act: Act,
        now: u64,
    ) -> ComfortResult<Reply> {
        let packs = &self.hub.packs;
        let mut next = self.hub.calendar.clone();
        let pack = |id: &str| {
            DefId::parse(id).map_err(|_| ComfortError::not_found("there is no such event pack"))
        };
        let answer = match act {
            Act::Claim(id) => return self.claim_event(account, id, now).await,
            Act::Plan {
                pack: id,
                hours,
                priority,
                start,
            } => {
                let start = match start.trim() {
                    "now" => now,
                    text => read_time(text, next.zone())?,
                };
                let ends = start.saturating_add(u64::from(hours) * HOUR_MS);
                let n = next.plan(packs, &pack(&id)?, (start, ends), priority, now)?;
                format!(
                    "Event #{n} runs from {} until {}, {}.",
                    write_time(start, next.zone()),
                    write_time(ends, next.zone()),
                    write_zone(next.zone())
                )
            }
            Act::Cancel(id) => {
                let plan = next.cancel(id)?;
                match plan.told {
                    Phase::Planned => format!("Event #{id} was taken out of the calendar."),
                    _ => format!("Event #{id} was stopped. Nobody gets a reward for it."),
                }
            }
            Act::Zone(text) => {
                next.set_zone(read_zone(&text)?)?;
                format!("The calendar is in {} now.", write_zone(next.zone()))
            }
            Act::Use(id, version) => {
                next.use_version(packs, &pack(&id)?, version)?;
                format!("Event pack {id} uses version {version} now.")
            }
            Act::Back(id) => {
                let version = next.roll_back(packs, &pack(&id)?)?;
                format!("Event pack {id} is back at version {version}.")
            }
        };
        let then = records::Follow {
            account: Some(account),
            answer,
            now,
            ..Default::default()
        };
        self.hub.calendar_log.change(next.clone(), then)?;
        self.hub.calendar = next;
        say("")
    }

    async fn claim_event(&mut self, account: AccountId, id: u64, now: u64) -> ComfortResult<Reply> {
        let gems = self.hub.calendar.claimable(id, account, now)?;
        // Until the results are stored, a crash could still change them.
        if !self.hub.calendar_log.outcomes().contains_key(&id) {
            return Err(ComfortError::conflict(
                "the results are being stored, try again in a moment",
            ));
        }
        if !self.hub.claiming_event.insert((account, id)) {
            return say("");
        }
        let key = format!("event:{id}:{}", account.get());
        let paid = self.ledger.reward_later(account, &key, gems).await;
        match paid {
            Ok(Reward::Known) => {
                // Paid before the server stopped, and only the note was lost.
                self.hub.claiming_event.remove(&(account, id));
                self.hub.calendar.mark_claimed(id, account);
                self.keep_calendar(Duration::ZERO);
                return say(format!("You have these {gems} gems already."));
            }
            Ok(Reward::Paid(ticket, purse)) => {
                let changes = [Change::Event { id, gems }, Change::Purse(purse)];
                self.unconfirmed.extend(changes.map(|change| Unconfirmed {
                    ticket,
                    account,
                    change,
                }));
            }
            Err(e) => {
                self.hub.claiming_event.remove(&(account, id));
                return Err(e);
            }
        }
        say("")
    }
    /// The payment is stored, or known not to be.
    pub(super) fn finish_event(&mut self, account: AccountId, id: u64, gems: u64, kept: bool) {
        self.hub.claiming_event.remove(&(account, id));
        if !kept {
            return;
        }
        self.hub.calendar.mark_claimed(id, account);
        self.keep_calendar(Duration::ZERO);
        let text = format!("`2{}:`` you got {gems} gems.", self.event_name(id));
        self.tell(account, &text);
        self.sound(account, sounds::Cue::Reward);
    }
}

#[cfg(test)]
mod tests {
    use super::super::ledger::tests::Dir;
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};

    fn pack(version: u32, goals: &str, more: &str) -> Pack {
        read(&format!(
            r#"{{"id":"fair","version":{version},"name":"Fair","about":"Dig.",
            "goals":{{{goals}}},"gems":40,"places":[20]{more}}}"#
        ))
        .unwrap()
    }
    async fn server(ledger: ledger::Ledger) -> Result<Connections> {
        let mut slots = super::super::tests::connections().await?;
        let all = &mut slots.hub.packs;
        all.add(pack(1, r#""break":2"#, r#","experience":150"#), |_| true)?;
        all.add(pack(2, r#""break":2,"fish":1"#, ""), |_| true)?;
        slots.hub.load(&ledger).await?;
        slots.ledger = ledger;
        Ok(slots)
    }
    fn drawn(sheet: ComfortResult<Sheet>) -> String {
        let (dialog, _) = sheet.unwrap().finish().unwrap();
        NativeRenderer.render(&dialog, "kd_1").unwrap()
    }
    fn plan(start: &str) -> Act {
        Act::Plan {
            pack: "fair".into(),
            hours: 1,
            priority: 0,
            start: start.into(),
        }
    }

    #[tokio::test]
    async fn an_event_is_closed_and_paid_once_although_the_server_was_off() -> Result<()> {
        let dir = Dir::new();
        let ledger = dir.open_with(ledger::Options::default()).await;
        let (_, ids) = Store::with(&ledger, ["Alpha", "Bravo", "Charlie"]).await?;
        let mut slots = server(ledger).await?;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        let world = WorldId::parse("FIELD")?;
        let begin = 1_798_761_600_000;
        let zone = Act::Zone("+07:00".into());
        slots.act_on_event(ids[0], zone, begin - 5).await?;
        slots
            .act_on_event(ids[0], plan("2027-01-01 07:00"), begin - 5)
            .await?;
        assert_eq!(slots.hub.calendar.plans()[&1].starts_at, begin);
        // Early, in time by one player after the other, and too late.
        let end = begin + HOUR_MS;
        for (who, at) in [
            (2, begin - 1),
            (1, begin),
            (0, begin),
            (0, end - 2),
            (1, end - 1),
        ] {
            slots.did(ids[who], &world, Deed::Broke(2), at);
        }
        slots.did(ids[2], &world, Deed::Broke(2), end);
        assert_eq!(slots.with_events(10, end - 1), 15);
        assert_eq!(slots.with_events(10, end), 10);
        let names = Names::default();
        let page = drawn(slots.event_page(&names, ids[0], 1, end - 1));
        assert!(
            page.contains("2027-01-01 07:00 until 2027-01-01 08:00, UTC+07:00"),
            "{page}"
        );
        assert!(
            page.contains("Break blocks: 2 of 2") && page.contains("40 gems"),
            "{page}"
        );
        assert!(slots.claim_event(ids[0], 1, end - 1).await.is_err());
        slots.save_records(true).await;
        drop(slots);

        // Off until long after the end.
        let late = end + 3 * 24 * HOUR_MS;
        let mut slots = server(dir.open_with(ledger::Options::default()).await).await?;
        slots.events_step(engine.state(), late).await;
        let closed = slots.hub.calendar.outcomes().clone();
        assert!(
            slots.claim_event(ids[0], 1, late).await.is_err(),
            "not stored yet"
        );
        slots.save_records(true).await;
        slots.events_step(engine.state(), late + 1).await;
        assert_eq!(*slots.hub.calendar.outcomes(), closed);
        let before = slots.ledger.bag(ids[0]).await?.1;
        for _ in 0..3 {
            slots.claim_event(ids[0], 1, late).await?;
        }
        // Paid, and the server dies before the note about it is stored.
        slots.ledger.store_edits().await;
        drop(slots);
        let mut slots = server(dir.open_with(ledger::Options::default()).await).await?;
        assert_eq!(slots.ledger.bag(ids[0]).await?.1, before + 60);
        slots.claim_event(ids[0], 1, late).await?;
        assert!(slots.claim_event(ids[0], 1, late).await.is_err());
        assert_eq!(slots.ledger.bag(ids[0]).await?.1, before + 60);
        let page = drawn(slots.event_page(&names, ids[1], 1, late));
        assert!(page.contains("2 took part, 2 reached all goals"), "{page}");
        assert!(page.contains("#2 ") && page.contains("|claim|"), "{page}");
        assert!(slots.claim_event(ids[2], 1, late).await.is_err());
        slots.confirm_edits(engine.state_mut()).await;
        Ok(())
    }

    /// The record is being written for another reason when the last counts become due.
    #[tokio::test]
    async fn the_last_counts_are_stored_when_the_server_stops() -> Result<()> {
        let mut slots = server(super::super::tests::connections().await?.ledger).await?;
        let (_, [id]) = Store::with(&slots.ledger, ["Player"]).await?;
        let world = WorldId::parse("FIELD")?;
        let now = 1_798_761_600_000;
        slots.act_on_event(id, plan("now"), now).await?;
        slots.save_records(false).await;
        slots.did(id, &world, Deed::Broke(2), now);
        slots.save_records(true).await;
        let (stored, _) = slots.ledger.calendar().await?;
        assert_eq!(stored, slots.hub.calendar);
        assert!(!stored.plans()[&1].scores.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn versions_change_and_cancelling_pays_nobody() -> Result<()> {
        let mut slots = server(super::super::tests::connections().await?.ledger).await?;
        let (_, [id]) = Store::with(&slots.ledger, ["Player"]).await?;
        let world = WorldId::parse("FIELD")?;
        let now = 1_798_761_600_000;
        slots.act_on_event(id, plan("now"), now).await?;
        for _ in 0..2 {
            slots.did(id, &world, Deed::Broke(2), now + 1);
        }
        slots
            .act_on_event(id, Act::Use("fair".into(), 2), now)
            .await?;
        let shown = |s: &Connections| drawn(s.event_page(&Names::default(), id, 1, now + 1));
        assert!(shown(&slots).contains("Catch fish: 0 of 1"));
        for bad in [
            Act::Use("fair".into(), 3),
            Act::Use("other".into(), 1),
            plan("tomorrow"),
        ] {
            assert!(slots.act_on_event(id, bad, now).await.is_err());
        }
        slots
            .act_on_event(id, Act::Back("fair".into()), now)
            .await?;
        assert!(!shown(&slots).contains("Catch fish"));
        slots.act_on_event(id, Act::Cancel(1), now).await?;
        assert!(slots.claim_event(id, 1, now + 2 * HOUR_MS).await.is_err());
        assert!(slots.event_page(&Names::default(), id, 1, now).is_err());
        Ok(())
    }

    #[test]
    fn own_packs_are_good_and_zones_are_read() {
        for text in OWN {
            read(text).unwrap().check(|raw| raw == 932).unwrap();
        }
        assert_eq!(read_zone("+07:00").unwrap(), 420);
        assert_eq!(
            (read_zone("7").unwrap(), read_zone("-3:30").unwrap()),
            (420, -210)
        );
        for bad in ["", "+", "7:60", "a", "007", "--7", "7:"] {
            assert!(read_zone(bad).is_err(), "{bad}");
        }
        assert_eq!(
            (span(59_000), span(3_900_000)),
            ("1 min".into(), "1 h 5 min".into())
        );
    }
}
