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
use crate::gameplay::{achievements, Collection, Source};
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

    /// What this deed is to a collection: the item and how it came by it. Selling a thing is
    /// not coming by it, and moving it from place to place, such as taking a block out of the
    /// bag and putting it down, gives no deed at all.
    fn discovery(self) -> Option<(ItemId, Source)> {
        let of = |raw: u32| ItemId::new(u64::from(raw));
        Some(match self {
            Self::Broke(raw) => (of(raw)?, Source::Gathered),
            Self::Planted(_) => return None,
            Self::Harvested(raw) => (of(raw)?, Source::Gathered),
            Self::Bought(raw, _) => (of(raw)?, Source::Bought),
            Self::Sold(..) => return None,
            Self::Caught(raw) => (of(raw)?, Source::Gathered),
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
        // Tutorial branches. A player picks one, and the other one stays closed for good. A
        // player who comes back does not get a second starter pack either.
        make(
            QuestBuilder::new("tutorial-grow", "A Gardener's Start").objective(
                "plant",
                "Plant a seed",
                Goal::AnyPlanted,
                of(1),
            ),
            "Seeds grow into trees. That is the loop of a garden.",
            10,
            None,
        ),
        make(
            QuestBuilder::new("tutorial-build", "A Builder's Start").objective(
                "break",
                "Break a block",
                Goal::AnyBroken,
                of(3),
            ),
            "Blocks become walls, floors and bridges. That is the loop of a build.",
            10,
            None,
        ),
    ]
});

/// The tutorial branches. While one is under way the other is closed, and the tutorial does not
/// begin again with a second starter pack.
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

/// The branch of the tutorial that this account has taken, if any.
fn taken_branch(log: &QuestLog, now: u64) -> Option<&'static str> {
    TUTORIAL
        .iter()
        .copied()
        .filter_map(|id| find(id).ok())
        .find(|m| log.status(&m.quest, now) != QuestStatus::Available)
        .map(|m| m.quest.id.as_str())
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
        if is_tutorial(id) && taken_branch(log, now).is_some_and(|t| t != id) {
            return s.text("Your other tutorial branch is taken. This one stays closed.");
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
    Ok(s.space().types("back", "Back", Tone::Plain, "/profile"))
}

fn collection_page(collection: &Collection) -> ComfortResult<Sheet> {
    let s = Sheet::new("achievements", "Achievements", cards::FIST)?
        .text("Everything you have come by, and what you have earned. Moving a thing you already have is not coming by it again.");

    // Achievements section
    let s = achievements().iter().fold(s, |s, a| {
        let color = if collection.earned(a.id.as_str()) {
            TextColor::Green
        } else if a.met(collection) {
            TextColor::Yellow
        } else {
            TextColor::Gray
        };
        let status = if collection.earned(a.id.as_str()) {
            "earned"
        } else if a.met(collection) {
            "ready"
        } else {
            "not yet"
        };
        s.space()
            .text(RichText::default().colored(format!("{}  ({})", a.name, status), color))
            .text(format!("  {}", a.about))
    });

    // Collections summary
    let count = collection.count();
    let s = s.space().text(format!(
        "`wCollection:`` {count} different item{}.",
        if count == 1 { "" } else { "s" }
    ));

    // Recent discoveries
    let discoveries = collection.discoveries();
    let recent = discoveries.iter().rev().take(10);
    let s = recent.fold(s, |s, d| {
        let source = match d.source {
            Source::Gathered => "found",
            Source::Bought => "bought",
            Source::Given => "given",
            Source::Crafted => "crafted",
        };
        s.text(format!("  · item {} ({source})", d.item.get()))
    });

    Ok(s.space().types("back", "Back", Tone::Plain, "/profile"))
}

impl Connections {
    pub(super) fn missions_page(&self, account: AccountId, now: u64) -> ComfortResult<Sheet> {
        page(self.hub.quests.of(account), now)
    }
    pub(super) fn achievements_page(&self, account: AccountId) -> ComfortResult<Sheet> {
        collection_page(self.hub.collections.of(account))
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
        let Some(event) =
            PlayerId::new(account.get()).and_then(|p| Some((p, deed.event(p, world)?)))
        else {
            return;
        };
        let log = self.hub.quests.log(account);
        let before = log.clone();
        let mut done = Vec::new();
        for m in ALL.iter() {
            let news = log.observe(&m.quest, event.0, &event.1, now);
            if news
                .iter()
                .any(|e| !matches!(e, DomainEvent::ObjectiveCompleted { .. }))
            {
                done.push(m.quest.name.as_str());
            }
        }
        if *log != before {
            self.keep_quests(KEEP);
            for name in done {
                let text =
                    format!("`2Mission done:`` {name}. Type `w/missions`` to take your reward.");
                self.tell(account, &text);
            }
        }
        if self.found(account, deed, now) {
            self.earning.insert(account);
        }
        self.record_guild_deed(account, deed, now);
    }

    /// Records what a player came by, once per item. Returns whether it was new, and
    /// so whether the achievements have to be looked at again.
    fn found(&mut self, account: AccountId, deed: Deed, now: u64) -> bool {
        let Some((item, source)) = deed.discovery() else {
            return false;
        };
        // A thing already in the collection is only moved, never come by again.
        let new = self
            .hub
            .collections
            .collection(account)
            .found(item, source, now);
        if matches!(new, Ok(true)) {
            self.keep_collections(KEEP);
            return true;
        }
        false
    }

    /// Earns what the collection now meets and pays its reward once. A record from
    /// before the collection existed is filled in here as well, so a restart or a
    /// second login never pays the same entry twice.
    pub(super) async fn collect_achievements(&mut self, account: AccountId) {
        let mut free = Vec::new();
        for a in achievements() {
            let met = !self.hub.collections.of(account).earned(a.id.as_str())
                && a.met(self.hub.collections.of(account));
            if !met {
                continue;
            }
            let gems = a.gems();
            if gems > 0 {
                let key = self
                    .hub
                    .collections
                    .of(account)
                    .reward_key(account, a.id.as_str());
                match self.ledger.reward_later(account, &key, gems).await {
                    // Paid before the server stopped, and only the note was lost.
                    Ok(Reward::Known) => {}
                    Ok(Reward::Paid(ticket, purse)) => {
                        let changes = [
                            Change::Achievements(vec![a.name.clone()]),
                            Change::Purse(purse),
                        ];
                        self.unconfirmed.extend(changes.map(|change| Unconfirmed {
                            ticket,
                            account,
                            change,
                        }));
                    }
                    // Not paid means not earned yet. It is tried again next time.
                    Err(_) => continue,
                }
            }
            let collection = self.hub.collections.collection(account);
            if !matches!(collection.earn(a.id.as_str()), Ok(true)) {
                continue;
            }
            collection.mark_paid(a.id.as_str());
            if gems == 0 {
                free.push(a.name.clone());
            }
        }
        self.keep_collections(Duration::ZERO);
        // Nothing paid for these, so nothing waits on the store.
        for name in free {
            let text = format!("`2Achievement earned:`` {name}. Type `w/achievements``.");
            self.tell(account, &text);
        }
    }

    /// Fills the collection of an account from whatever it holds, once, for records
    /// made before collections existed. Nothing is paid for it, and it never runs twice.
    pub(super) fn fill_collection(&mut self, account: AccountId, held: &[(ItemId, u32)], now: u64) {
        let collection = self.hub.collections.collection(account);
        // The tools nobody can lose are not things a player came by.
        let held: Vec<(ItemId, u32)> = held
            .iter()
            .filter(|(item, _)| !matches!(item.get(), 18 | 32))
            .copied()
            .collect();
        let Ok(added) = collection.backfill(&held, now) else {
            return;
        };
        // What a stored bag completes is written down as earned by itself, and its
        // reward is left to the first thing the player comes by from now on.
        let _ = crate::gameplay::earned_now(collection);
        if added.is_empty() {
            return;
        }
        self.keep_collections(Duration::ZERO);
    }

    /// Stores the collections soon, or at once after something that matters.
    pub(super) fn keep_collections(&mut self, wait: Duration) {
        let due = Instant::now() + wait;
        let old = self.hub.collections_due.get_or_insert(due);
        *old = due.min(*old);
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
                // One branch of the tutorial only. The other stays closed for good.
                if let Some(other) = other_tutorial(id) {
                    let status = self.hub.quests.of(account).status(&other.quest, now);
                    if status != QuestStatus::Available {
                        return Err(ComfortError::conflict(format!(
                            "{} is already taken",
                            other.quest.name
                        )));
                    }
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

    /// Coming by a thing counts once, also when it is bought or moved, and the
    /// achievement it completes pays once, also after a restart.
    #[tokio::test]
    async fn an_achievement_is_earned_and_paid_once_across_a_restart() -> Result<()> {
        let dir = Dir::new();
        let (id, world) = {
            let mut slots = super::super::tests::connections().await?;
            slots.ledger = dir.open().await;
            slots.hub.load(&slots.ledger).await?;
            let (_, [id]) = Store::with(&slots.ledger, ["Player"]).await?;
            (slots.accounts[0], slots.writers[0]) = (Some(id), Some(id));
            let world = WorldId::parse("FIELD")?;
            let gems = slots.ledger.bag(id).await?.1;

            // Coming by a seed and a stone. Planting the seed is not coming by it.
            slots.did(id, &world, Deed::Planted(3), 10);
            assert_eq!(slots.hub.collections.of(id).count(), 0);
            slots.did(id, &world, Deed::Harvested(3), 10);
            slots.did(id, &world, Deed::Broke(2), 20);
            slots.save_records(true).await;
            slots.ledger.store_edits().await;
            slots
                .confirm_edits(ComfortEngine::new(ComfortConfig::default())?.state_mut())
                .await;
            slots.save_records(true).await;
            assert!(slots.hub.collections.of(id).has(ItemId::new(3).unwrap()));
            assert!(slots.hub.collections.of(id).earned("first-seed"));
            assert!(slots.hub.collections.of(id).earned("first-stone"));
            assert_eq!(slots.hub.collections.of(id).count(), 2);
            assert_eq!(slots.ledger.bag(id).await?.1, gems, "these pay nothing");

            // Moving the same stone again, and buying it, is not coming by it again.
            slots.did(id, &world, Deed::Broke(2), 30);
            slots.did(id, &world, Deed::Bought(2, 5), 40);
            slots.save_records(true).await;
            assert_eq!(slots.hub.collections.of(id).count(), 2);
            let stone = slots
                .hub
                .collections
                .of(id)
                .discoveries()
                .into_iter()
                .find(|d| d.item == ItemId::new(2).unwrap())
                .unwrap();
            assert_eq!(stone.at, 20);

            // Five different things earn the one that pays.
            for deed in [Deed::Broke(10), Deed::Broke(4), Deed::Broke(7)] {
                slots.did(id, &world, deed, 50);
            }
            slots.ledger.store_edits().await;
            slots
                .confirm_edits(ComfortEngine::new(ComfortConfig::default())?.state_mut())
                .await;
            slots.save_records(true).await;
            assert_eq!(slots.hub.collections.of(id).count(), 5);
            assert!(slots.hub.collections.of(id).earned("young-collector"));
            assert_eq!(slots.ledger.bag(id).await?.1, gems + 5, "paid once");

            // A second report of the same deeds pays nothing again.
            slots.did(id, &world, Deed::Broke(7), 60);
            slots.ledger.store_edits().await;
            slots
                .confirm_edits(ComfortEngine::new(ComfortConfig::default())?.state_mut())
                .await;
            assert_eq!(slots.ledger.bag(id).await?.1, gems + 5);
            slots.ledger.shut().await?;
            (id, world)
        };
        // A restart reads the collection again. Nothing is paid twice.
        let mut slots = super::super::tests::connections().await?;
        slots.ledger = dir.open().await;
        slots.hub.load(&slots.ledger).await?;
        let gems = slots.ledger.bag(id).await?.1;
        assert_eq!(slots.hub.collections.of(id).count(), 5);
        assert!(slots.hub.collections.of(id).earned("young-collector"));
        slots.did(id, &world, Deed::Broke(10), 70);
        slots.ledger.store_edits().await;
        slots
            .confirm_edits(ComfortEngine::new(ComfortConfig::default())?.state_mut())
            .await;
        assert_eq!(slots.ledger.bag(id).await?.1, gems);
        Ok(())
    }

    /// A record made before collections existed is filled in from what the account
    /// holds. It is written once, and nothing is paid for it.
    #[tokio::test]
    async fn a_backfill_of_a_stored_bag_is_written_once_and_pays_nothing() -> Result<()> {
        let mut slots = super::super::tests::connections().await?;
        let (_, [id]) = Store::with(&slots.ledger, ["Player"]).await?;
        let gems = slots.ledger.bag(id).await?.1;
        let held = [(ItemId::new(2).unwrap(), 30), (ItemId::new(3).unwrap(), 2)];
        slots.fill_collection(id, &held, 100);
        assert_eq!(slots.hub.collections.of(id).count(), 2);
        assert!(slots.hub.collections.of(id).earned("first-stone"));
        // A second login over the same bag changes nothing and pays nothing.
        slots.fill_collection(id, &held, 200);
        assert_eq!(slots.hub.collections.of(id).count(), 2);
        assert_eq!(slots.ledger.bag(id).await?.1, gems);
        slots.save_records(true).await;
        assert_eq!(slots.hub.collections.of(id).discoveries()[0].at, 100);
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
            slots.did(id, &world, Deed::Planted(3), 5);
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

            assert_eq!(after, gems + 10);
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

        assert_eq!(credits, 110, "one starter pack only");
        slots.save_records(true).await;
        let _ = world;
        Ok(())
    }
}
