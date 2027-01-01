//! Missions: what a player has done, counted once it is stored, and rewards for it. Some of
//! them also give a title.
use super::hub::{say, Reply};
use super::ledger::rewards::Reward;
use super::menus::{Place, Sheet};
use super::tools::{Change, Unconfirmed};
use super::*;
use crate::base::DefId;
use crate::dialogs::Tone;
use crate::economy::Bundle;
use crate::events::DomainEvent;
use crate::gameplay::{Goal, Quest, QuestBuilder, QuestLog, QuestStatus};
use crate::players::Title;
use crate::text::{RichText, TextColor};
use std::sync::LazyLock;

/// How long counts may wait. A crash loses at most this much of them, and never a reward.
const KEEP: Duration = Duration::from_secs(5);

/// Something a player did that is in a stored batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Deed {
    Broke(u32),
    Placed(u32),
    Planted(u32),
    Harvested(u32),
    Bought(u32, u32),
    Sold(u32, u32),
    Caught(u32),
}
impl Deed {
    /// What missions hear of it, if they count it.
    fn event(self, player: PlayerId, world: &WorldId) -> Option<DomainEvent> {
        let of = |raw: u32| ItemId::new(raw.into());
        Some(match self {
            Self::Broke(raw) => DomainEvent::BlockBroken {
                player,
                world: world.clone(),
                pos: crate::base::TilePos::new(0, 0),
                item: of(raw)?,
            },
            Self::Placed(raw) => DomainEvent::BlockPlaced {
                player,
                item: of(raw)?,
            },
            Self::Planted(raw) => DomainEvent::Planted {
                player,
                item: of(raw)?,
            },
            Self::Harvested(raw) => DomainEvent::Harvested {
                player,
                item: of(raw)?,
            },
            Self::Caught(_) => return None,
            Self::Bought(raw, count) => DomainEvent::Bought {
                player,
                item: of(raw)?,
                count,
            },
            Self::Sold(raw, count) => DomainEvent::Sold {
                player,
                item: of(raw)?,
                count,
            },
        })
    }
}

struct Mission {
    quest: Quest,
    about: &'static str,
    gems: u64,
    title: Option<Title>,
}

/// All of them, in the order of the page.
static ALL: LazyLock<Vec<Mission>> = LazyLock::new(|| {
    // For tests that play a mission. Nobody has hours for that.
    let quick = std::env::var_os("KELP_QA_QUICK_MISSIONS").is_some();
    let of = |n: u32| if quick { n.div_ceil(10) } else { n };
    let make = |quest: QuestBuilder, about, gems, title| Mission {
        quest: quest
            .reward(Bundle::default().money(&ledger::gem(), gems))
            .build()
            .expect("missions are valid"),
        about,
        gems,
        title,
    };
    vec![
        make(
            QuestBuilder::achievement("first-furrow", "First Furrow")
                .objective("break", "Break blocks", Goal::AnyBroken, of(3))
                .objective("plant", "Plant a seed", Goal::AnyPlanted, of(1))
                .objective("harvest", "Harvest a ripe tree", Goal::AnyHarvested, of(1)),
            "Blocks leave seeds, seeds become trees, and ripe trees give more blocks.",
            10,
            None,
        ),
        // Two ways to go on. Whoever takes one leaves the other closed, unless they give it up.
        make(
            QuestBuilder::new("tutorial-grow", "A Gardener's Start")
                .objective("plant", "Plant seeds", Goal::AnyPlanted, of(5))
                .objective("harvest", "Harvest ripe trees", Goal::AnyHarvested, of(5))
                .after("first-furrow"),
            "Choose this one to live from trees.",
            20,
            None,
        ),
        make(
            QuestBuilder::new("tutorial-build", "A Builder's Start")
                .objective("place", "Place blocks", Goal::AnyPlaced, of(25))
                .objective("break", "Break blocks", Goal::AnyBroken, of(10))
                .after("first-furrow"),
            "Choose this one to shape a world of your own.",
            20,
            None,
        ),
        make(
            QuestBuilder::new("garden-keeper", "Garden Keeper")
                .objective("plant", "Plant seeds", Goal::AnyPlanted, of(20))
                .objective("harvest", "Harvest ripe trees", Goal::AnyHarvested, of(20))
                .objective(
                    "sell",
                    "Sell goods in a vending machine",
                    Goal::AnySold,
                    of(10),
                )
                .after("first-furrow"),
            "A garden that others live from.",
            60,
            Some(Title::GardenKeeper),
        ),
        make(
            QuestBuilder::new("day-in-the-field", "A Day in the Field")
                .objective("break", "Break blocks", Goal::AnyBroken, of(40))
                .objective("harvest", "Harvest ripe trees", Goal::AnyHarvested, of(8))
                .after("first-furrow")
                .daily(0),
            "New every day, at midnight of the server.",
            12,
            None,
        ),
    ]
});

/// The branches after First Furrow.
const TUTORIAL: [&str; 2] = ["tutorial-grow", "tutorial-build"];

fn is_tutorial(id: &str) -> bool {
    TUTORIAL.contains(&id)
}

/// The other branch of the tutorial, if `id` is one of them.
fn other_tutorial(id: &str) -> Option<&'static Mission> {
    if !is_tutorial(id) {
        return None;
    }
    TUTORIAL
        .iter()
        .find(|o| **o != id)
        .and_then(|o| find(o).ok())
}

fn is_taken(status: QuestStatus) -> bool {
    !matches!(status, QuestStatus::Locked | QuestStatus::Available)
}
/// Whether the player went the other way.
fn is_closed(id: &str, log: &QuestLog, now: u64) -> bool {
    other_tutorial(id).is_some_and(|o| is_taken(log.status(&o.quest, now)))
}

fn find(id: &str) -> ComfortResult<&'static Mission> {
    let found = ALL.iter().find(|m| m.quest.id.as_str() == id);
    found.ok_or_else(|| ComfortError::not_found("there is no such mission"))
}
/// Names of all missions, for commands.
pub(super) fn ids() -> Vec<&'static str> {
    ALL.iter().map(|m| m.quest.id.as_str()).collect()
}
/// Whether the mission of a title was finished and paid.
pub(super) fn has_earned(log: &QuestLog, title: Title, now: u64) -> bool {
    let mut of_title = ALL.iter().filter(|m| m.title == Some(title));
    of_title.any(|m| log.status(&m.quest, now) == QuestStatus::Claimed)
}
/// What a title is for, if it is for a mission.
pub(super) fn mission_of(title: Title) -> Option<&'static str> {
    let found = ALL.iter().find(|m| m.title == Some(title));
    found.map(|m| m.quest.name.as_str())
}

/// What a player should do next.
pub(super) struct Hint {
    pub text: String,
    /// Whether it belongs to the first mission, for players who do not know the game yet.
    pub first: bool,
}
/// The first reward that waits, or else a mission under way, or else a new one.
pub(super) fn next_goal(log: &QuestLog, now: u64) -> Option<Hint> {
    let with = |wanted: QuestStatus| {
        let mut open = ALL.iter().filter(|m| log.status(&m.quest, now) == wanted);
        open.find(|m| !is_closed(m.quest.id.as_str(), log, now))
    };
    let name = |m: &Mission| m.quest.name.clone();
    let of = |m: &Mission, text| Hint {
        text,
        first: m.quest.automatic,
    };
    if let Some(m) = with(QuestStatus::Complete) {
        let text = format!(
            "`2{}`` is done. Type `w/missions`` to take your reward.",
            name(m)
        );
        return Some(of(m, text));
    }
    if let Some(m) = with(QuestStatus::Active) {
        let step = next_step(m, log, now)?;
        return Some(of(m, format!("`9{}:`` {step}", name(m))));
    }
    let m = with(QuestStatus::Available)?;
    let text = format!(
        "New mission: `9{}``. Type `w/missions`` to start it.",
        name(m)
    );
    Some(of(m, text))
}
/// The first part of a mission that is not done, with its count.
fn next_step(m: &Mission, log: &QuestLog, now: u64) -> Option<String> {
    let mut steps = m.quest.objectives.iter().zip(log.counts(&m.quest, now));
    let (step, (done, of)) = steps.find(|(_, (done, of))| done < of)?;
    Some(format!("{}, {done} of {of}", step.text))
}
/// Whether a count is worth a line on the screen: every one of a few, or each quarter of many.
fn worth_telling(before: u32, after: u32, of: u32) -> bool {
    let quarter = |n: u32| u64::from(n) * 4 / u64::from(of.max(1));
    after > before && (of <= 5 || quarter(after) > quarter(before))
}
/// How far a deed has brought a mission, if that is worth a line.
fn progress(m: &Mission, before: &QuestLog, log: &QuestLog, now: u64) -> Option<String> {
    let counts = before.counts(&m.quest, now);
    let steps = m.quest.objectives.iter().zip(log.counts(&m.quest, now));
    let ((step, (done, of)), _) = steps
        .zip(counts)
        .find(|((_, (done, of)), old)| worth_telling(old.0, *done, *of))?;
    let name = &m.quest.name;
    if done < of {
        return Some(format!("`9{name}:`` {}, {done} of {of}", step.text));
    }
    let next = next_step(m, log, now)?;
    Some(format!("`9{name}:`` `2{}, done!`` Next: {next}", step.text))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Start,
    Claim,
    Drop,
}

fn page(log: &QuestLog, now: u64) -> ComfortResult<Sheet> {
    let s = Sheet::new("missions", "Missions", cards::FIST)?
        .text("What you do counts as soon as the server has stored it.");
    let s = ALL.iter().fold(s, |s, m| {
        let (id, status) = (m.quest.id.as_str(), log.status(&m.quest, now));
        let word = match status {
            QuestStatus::Locked => ("locked", TextColor::Gray),
            QuestStatus::Available => ("new", TextColor::Yellow),
            QuestStatus::Active => ("under way", TextColor::White),
            QuestStatus::Complete => ("done, reward waiting", TextColor::Green),
            QuestStatus::Claimed => ("finished", TextColor::Gray),
        };
        let name = RichText::default().colored(&m.quest.name, TextColor::White);
        let s = s
            .space()
            .text(name.colored(format!("  {}", word.0), word.1));
        if status == QuestStatus::Locked {
            let first = m
                .quest
                .requires
                .iter()
                .filter_map(|id| find(id.as_str()).ok());
            let first: Vec<_> = first.map(|m| m.quest.name.as_str()).collect();
            return s.text(format!("Finish {} first.", first.join(" and ")));
        }
        if is_closed(id, log, now) {
            return s.text("You chose the other start, so this one stays closed.");
        }
        let mut prize = format!("{} gems", m.gems);
        if let Some(title) = m.title {
            prize += &format!(" and the title {}", title.label());
        }
        let s = s.text(format!("{} Reward: {prize}.", m.about));
        if status == QuestStatus::Claimed {
            return s;
        }
        let steps = m.quest.objectives.iter().zip(log.counts(&m.quest, now));
        let s = steps.fold(s, |s, (step, (done, of))| {
            let color = match done >= of {
                true => TextColor::Green,
                false => TextColor::White,
            };
            s.text(RichText::default().colored(format!("{}: {done} of {of}", step.text), color))
        });
        let button = |s: Sheet, key: &str, label: &str, tone| {
            s.types(
                &format!("{key}.{id}"),
                &format!("{label}: {}", m.quest.name),
                tone,
                format!("/mission {key} {id}"),
            )
        };
        match status {
            QuestStatus::Available => button(s, "start", "Start", Tone::Primary),
            QuestStatus::Complete => button(s, "claim", "Take reward", Tone::Primary),
            QuestStatus::Active if !m.quest.automatic => button(s, "drop", "Give up", Tone::Danger),
            _ => s,
        }
    });
    let s = s.space().go("events", "Events", Place::Events(0));
    Ok(s.back_to_profile())
}

impl Connections {
    pub(super) fn missions_page(&self, account: AccountId, now: u64) -> ComfortResult<Sheet> {
        page(self.hub.quests.of(account), now)
    }
    /// Stores the logs soon, or at once after something that matters.
    fn keep_quests(&mut self, wait: Duration) {
        let due = Instant::now() + wait;
        let old = self.hub.quests_due.get_or_insert(due);
        *old = due.min(*old);
    }

    /// Counts what was stored. Whoever did it may be offline, such as somebody whose goods
    /// were sold.
    pub(super) fn did(&mut self, account: AccountId, world: &WorldId, deed: Deed, now: u64) {
        self.did_for_events(account, deed, now);
        self.count_deed(account, deed);
        if let Deed::Planted(seed) = deed {
            self.planted(account, seed);
        }
        if matches!(deed, Deed::Bought(..) | Deed::Sold(..)) {
            self.sound(account, sounds::Cue::Sale);
        }
        let Some(event) =
            PlayerId::new(account.get()).and_then(|p| Some((p, deed.event(p, world)?)))
        else {
            return;
        };
        let log = self.hub.quests.log(account);
        let before = log.clone();
        let (mut done, mut steps) = (Vec::new(), Vec::new());
        for m in ALL.iter() {
            let news = log.observe(&m.quest, event.0, &event.1, now);
            if news
                .iter()
                .any(|e| !matches!(e, DomainEvent::ObjectiveCompleted { .. }))
            {
                done.push(m.quest.name.as_str());
            } else {
                steps.extend(progress(m, &before, log, now));
            }
        }
        if *log != before {
            self.keep_quests(KEEP);
            for name in done {
                let text =
                    format!("`2Mission done:`` {name}. Type `w/missions`` to take your reward.");
                self.tell(account, &text);
                steps = vec![text];
            }
            // One line fits the middle of the screen.
            if let (Some(i), Some(text)) = (self.slot_of(account), steps.first()) {
                self.hub.push(1 << i, crate::logon::overlay(text));
            }
        }
        self.record_guild_deed(account, deed, now);
    }

    pub(super) async fn act_on_mission(
        &mut self,
        account: AccountId,
        act: Act,
        id: &str,
        now: u64,
    ) -> ComfortResult<Reply> {
        let mission = find(id)?;
        let (quest, name) = (&mission.quest, &mission.quest.name);
        match act {
            Act::Start => {
                if is_closed(id, self.hub.quests.of(account), now) {
                    let text = "you chose the other start already";
                    return Err(ComfortError::conflict(text));
                }
                self.hub.quests.log(account).start(quest, now)?;
            }
            Act::Drop if quest.automatic => {
                return Err(ComfortError::conflict("this mission goes on by itself"))
            }
            Act::Drop => self.hub.quests.log(account).abandon(quest, now)?,
            Act::Claim => {
                if self.hub.quests.of(account).status(quest, now) != QuestStatus::Complete {
                    return Err(ComfortError::conflict("this mission is not done"));
                }
                // A second press must not take the first payment for an old one.
                let claim = (account, quest.id.clone());
                if self.hub.claiming.contains(&claim) {
                    return say("");
                }
                let key = quest.claim_key(account, now);
                match self
                    .ledger
                    .reward_later(account, &key, mission.gems)
                    .await?
                {
                    Reward::Known => self.finish_mission(account, &quest.id, now),
                    Reward::Paid(ticket, gems) => {
                        self.hub.claiming.insert(claim);
                        let changes = [Change::Mission(quest.id.clone()), Change::Purse(gems)];
                        self.unconfirmed.extend(changes.map(|change| Unconfirmed {
                            ticket,
                            account,
                            change,
                        }));
                    }
                }
                return say("");
            }
        }
        self.keep_quests(Duration::ZERO);
        say(match act {
            Act::Start => format!("Mission started: {name}."),
            _ => format!("You gave up {name}. Its counts are gone."),
        })
    }

    /// The payment is stored. Only now is there anything to see or hear.
    pub(super) fn rewarded(&mut self, account: AccountId, id: DefId, kept: bool, now: u64) {
        self.hub.claiming.remove(&(account, id.clone()));
        if kept {
            self.finish_mission(account, &id, now);
        }
    }
    fn finish_mission(&mut self, account: AccountId, id: &DefId, now: u64) {
        let Ok(mission) = find(id.as_str()) else {
            return;
        };
        // At midnight a daily one begins again. It was paid all the same.
        let _ = self
            .hub
            .quests
            .log(account)
            .mark_claimed(&mission.quest, now);
        self.keep_quests(Duration::ZERO);
        let (name, gems) = (&mission.quest.name, mission.gems);
        let mut text = format!("`2{name}:`` you got {gems} gems.");
        if let Some(title) = mission.title {
            text += &format!(
                " You may wear the title `6{}`` now, see `w/title``.",
                title.label()
            );
        }
        self.tell(account, &text);
        self.sound(account, sounds::Cue::Reward);
    }
}

#[cfg(test)]
mod tests {
    use super::super::ledger::tests::Dir;
    use super::*;
    use crate::dialogs::render::{NativeRenderer, Renderer};

    fn drawn(log: &QuestLog) -> String {
        let (dialog, _) = page(log, 5).unwrap().finish().unwrap();
        NativeRenderer.render(&dialog, "kd_1").unwrap()
    }

    #[test]
    fn few_counts_are_told_each_and_many_by_quarters() {
        assert!((0..3).all(|n| worth_telling(n, n + 1, 3)));
        let told: Vec<_> = (0..40).filter(|n| worth_telling(*n, n + 1, 40)).collect();
        assert_eq!(told, [9, 19, 29, 39]);
        assert!(!worth_telling(3, 3, 3));
        let hint = next_goal(&QuestLog::default(), 5).unwrap();
        assert!(hint.first && hint.text.contains("Break blocks, 0 of 3"));
    }

    #[tokio::test]
    async fn a_mission_is_counted_paid_and_told_once() -> Result<()> {
        let mut slots = super::super::tests::connections().await?;
        let (_, [id]) = Store::with(&slots.ledger, ["Player"]).await?;
        let mut engine = ComfortEngine::new(ComfortConfig::default())?;
        (slots.accounts[0], slots.writers[0]) = (Some(id), Some(id));
        let world = WorldId::parse("FIELD")?;
        let shown = drawn(slots.hub.quests.of(id));
        assert!(
            shown.contains("Break blocks: 0 of 3") && shown.contains("Finish First Furrow first")
        );
        for deed in [
            Deed::Broke(2),
            Deed::Broke(10),
            Deed::Broke(2),
            Deed::Broke(2),
            Deed::Planted(3),
        ] {
            slots.did(id, &world, deed, 5);
        }
        let claim = |slots: &Connections| slots.hub.quests.of(id).clone();
        assert!(slots
            .act_on_mission(id, Act::Claim, "first-furrow", 5)
            .await
            .is_err());
        slots.did(id, &world, Deed::Harvested(3), 5);
        assert!(drawn(&claim(&slots)).contains("|claim.first-furrow|"));
        let gems = slots.ledger.bag(id).await?.1;
        for _ in 0..3 {
            slots
                .act_on_mission(id, Act::Claim, "first-furrow", 5)
                .await?;
        }
        assert!(drawn(&claim(&slots)).contains("|claim."), "not stored yet");
        slots.ledger.store_edits().await;
        slots.confirm_edits(engine.state_mut()).await;
        assert!(slots
            .act_on_mission(id, Act::Claim, "first-furrow", 5)
            .await
            .is_err());
        assert_eq!(slots.ledger.bag(id).await?.1, gems + 10);
        assert_eq!(slots.hub.cues, [(id, sounds::Cue::Reward)], "one sound");
        // The next one can be started, and given up.
        slots
            .act_on_mission(id, Act::Start, "garden-keeper", 5)
            .await?;
        slots.did(id, &world, Deed::Sold(2, 4), 5);
        assert!(drawn(&claim(&slots)).contains("vending machine: 4 of 10"));
        slots
            .act_on_mission(id, Act::Drop, "garden-keeper", 5)
            .await?;
        assert!(drawn(&claim(&slots)).contains("|start.garden-keeper|"));
        assert!(slots
            .act_on_mission(id, Act::Drop, "first-furrow", 5)
            .await
            .is_err());
        // The logs survive a restart.
        slots.save_records(true).await;
        let (stored, _) = slots.ledger.quests().await?;
        assert_eq!(stored.of(id), slots.hub.quests.of(id));
        Ok(())
    }

    /// The payment was stored, and the server died before the note about it was.
    #[tokio::test]
    async fn a_payment_without_its_note_is_not_repeated() -> Result<()> {
        let mut slots = super::super::tests::connections().await?;
        let (_, [id]) = Store::with(&slots.ledger, ["Player"]).await?;
        let world = WorldId::parse("FIELD")?;
        for deed in [Deed::Broke(2), Deed::Broke(2), Deed::Broke(2)] {
            slots.did(id, &world, deed, 5);
        }
        slots.did(id, &world, Deed::Planted(3), 5);
        slots.did(id, &world, Deed::Harvested(3), 5);
        let key = find("first-furrow")?.quest.claim_key(id, 5);
        slots.ledger.reward_later(id, &key, 10).await?;
        slots.ledger.store_edits().await;
        let gems = slots.ledger.bag(id).await?.1;
        slots
            .act_on_mission(id, Act::Claim, "first-furrow", 5)
            .await?;
        let first = &find("first-furrow")?.quest;
        assert_eq!(
            slots.hub.quests.of(id).status(first, 5),
            QuestStatus::Claimed
        );
        assert_eq!(slots.ledger.bag(id).await?.1, gems);
        Ok(())
    }

    /// A tutorial branch is taken once. The other one stays closed, also after a restart,
    /// and a player who comes back gets no second starter pack.
    #[tokio::test]
    async fn a_tutorial_branch_is_taken_once_and_the_step_survives_a_restart() -> Result<()> {
        let dir = Dir::new();
        let (id, world) = {
            let mut slots = super::super::tests::connections().await?;
            slots.ledger = dir.open().await;
            slots.hub.load(&slots.ledger).await?;
            let (_, [id]) = Store::with(&slots.ledger, ["Player"]).await?;

            let world = WorldId::parse("FIELD")?;
            // The branches open after the first mission.
            assert!(slots
                .act_on_mission(id, Act::Start, "tutorial-grow", 5)
                .await
                .is_err());
            for deed in [Deed::Broke(2), Deed::Broke(2), Deed::Broke(2)] {
                slots.did(id, &world, deed, 5);
            }
            slots.did(id, &world, Deed::Planted(3), 5);
            slots.did(id, &world, Deed::Harvested(3), 5);
            slots
                .act_on_mission(id, Act::Claim, "first-furrow", 5)
                .await?;
            slots.ledger.store_edits().await;
            slots
                .confirm_edits(ComfortEngine::new(ComfortConfig::default())?.state_mut())
                .await;
            let hint = next_goal(slots.hub.quests.of(id), 5).unwrap();
            assert!(hint.text.contains("A Gardener's Start"), "{}", hint.text);
            slots
                .act_on_mission(id, Act::Start, "tutorial-grow", 5)
                .await?;
            assert!(drawn(slots.hub.quests.of(id)).contains("under way"));
            // The other branch cannot be started, before or after the first is finished.
            assert!(slots
                .act_on_mission(id, Act::Start, "tutorial-build", 5)
                .await
                .is_err());
            assert!(drawn(slots.hub.quests.of(id)).contains("stays closed"));
            // The step is counted once it is stored.
            for _ in 0..5 {
                slots.did(id, &world, Deed::Planted(3), 5);
                slots.did(id, &world, Deed::Harvested(3), 5);
            }
            assert!(drawn(slots.hub.quests.of(id)).contains("|claim.tutorial-grow|"));
            slots.save_records(true).await;
            let gems = slots.ledger.bag(id).await?.1;

            slots
                .act_on_mission(id, Act::Claim, "tutorial-grow", 5)
                .await?;
            slots.ledger.store_edits().await;
            slots
                .confirm_edits(ComfortEngine::new(ComfortConfig::default())?.state_mut())
                .await;
            slots.save_records(true).await;
            assert!(slots
                .act_on_mission(id, Act::Start, "tutorial-build", 5)
                .await
                .is_err());
            let after = slots.ledger.bag(id).await?.1;

            assert_eq!(after, gems + 20);
            slots.ledger.shut().await?;
            (id, world)
        };
        // A restart reads the logs again. The branch is still taken, and nothing is paid again.
        let mut slots = super::super::tests::connections().await?;
        slots.ledger = dir.open().await;
        slots.hub.load(&slots.ledger).await?;
        assert!(slots
            .act_on_mission(id, Act::Start, "tutorial-build", 5)
            .await
            .is_err());
        assert!(drawn(slots.hub.quests.of(id)).contains("finished"));
        let (_, credits, _) = slots.ledger.bag(id).await?;

        assert_eq!(credits, 130, "one starter pack only");
        slots.save_records(true).await;
        let _ = world;
        Ok(())
    }
}
