use crate::base::{
    AccountId, ComfortError, ComfortResult, ContainerId, DefId, ItemId, PlayerId, WorldId,
};
use crate::economy::{Bundle, TransactionBuilder};
use crate::events::DomainEvent;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What advances an objective. Matched against committed events only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    Gain(ItemId),
    Use(ItemId),
    Break(ItemId),
    Harvest(ItemId),
    Visit(WorldId),
    /// Completed by reaching the level given as the objective's count.
    Level,
    /// Any item, whichever it is.
    AnyBroken,
    AnyPlaced,
    AnyPlanted,
    AnyHarvested,
    AnyBought,
    AnySold,
}

impl Goal {
    fn progress(&self, player: PlayerId, event: &DomainEvent) -> Option<Progress> {
        use DomainEvent as E;
        Some(match (self, event) {
            (
                Self::Gain(i),
                E::ItemGained {
                    player: p,
                    item,
                    count,
                },
            ) if *p == player && i == item => Progress::Add(*count),
            (Self::Use(i), E::ItemUsed { player: p, item }) if *p == player && i == item => {
                Progress::Add(1)
            }
            (
                Self::Break(i),
                E::BlockBroken {
                    player: p, item, ..
                },
            ) if *p == player && i == item => Progress::Add(1),
            (Self::Harvest(i), E::Harvested { player: p, item }) if *p == player && i == item => {
                Progress::Add(1)
            }
            (Self::Visit(w), E::PlayerEnteredWorld { player: p, world })
                if *p == player && w == world =>
            {
                Progress::Add(1)
            }
            (Self::Level, E::PlayerLevelled { player: p, level }) if *p == player => {
                Progress::Reach(*level)
            }
            (Self::AnyBroken, E::BlockBroken { player: p, .. })
            | (Self::AnyPlaced, E::BlockPlaced { player: p, .. })
            | (Self::AnyPlanted, E::Planted { player: p, .. })
            | (Self::AnyHarvested, E::Harvested { player: p, .. })
                if *p == player =>
            {
                Progress::Add(1)
            }
            (
                Self::AnyBought,
                E::Bought {
                    player: p, count, ..
                },
            )
            | (
                Self::AnySold,
                E::Sold {
                    player: p, count, ..
                },
            ) if *p == player => Progress::Add(*count),
            _ => return None,
        })
    }
}
enum Progress {
    Add(u32),
    Reach(u32),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Objective {
    pub id: DefId,
    pub text: String,
    pub goal: Goal,
    pub count: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    #[default]
    Never,
    /// Resets at midnight in this offset from UTC, in minutes.
    Daily(i16),
}

/// Quest, daily task, challenge, tutorial or achievement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quest {
    pub id: DefId,
    pub name: String,
    pub objectives: Vec<Objective>,
    #[serde(default)]
    pub reward: Bundle,
    #[serde(default)]
    pub requires: BTreeSet<DefId>,
    /// Objectives count only once the previous one is complete.
    #[serde(default)]
    pub sequential: bool,
    #[serde(default)]
    pub repeat: Repeat,
    /// Active for everyone without being started, as for achievements.
    #[serde(default)]
    pub automatic: bool,
}

impl Quest {
    pub fn validate(&self) -> ComfortResult<()> {
        let ids: BTreeSet<_> = self.objectives.iter().map(|o| &o.id).collect();
        if self.name.trim().is_empty()
            || self.objectives.is_empty()
            || self.objectives.len() > 32
            || ids.len() != self.objectives.len()
            || self.objectives.iter().any(|o| o.count == 0)
            || self.requires.contains(&self.id)
        {
            return Err(ComfortError::validation(format!(
                "quest {} is invalid",
                self.id
            )));
        }
        Ok(())
    }
    /// Key of the payment. The same for every attempt within one repetition.
    pub fn claim_key(&self, account: AccountId, now: u64) -> String {
        format!("quest:{}:{}:{}", account.get(), self.id, self.period(now))
    }
    /// Number of the current repetition. Zero for quests that do not repeat.
    fn period(&self, now: u64) -> u64 {
        match self.repeat {
            Repeat::Never => 0,
            Repeat::Daily(offset) => {
                (now as i64 / 60_000 + i64::from(offset))
                    .div_euclid(1440)
                    .max(0) as u64
                    + 1
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestStatus {
    /// Prerequisites are missing.
    Locked,
    Available,
    Active,
    /// All objectives done, reward not claimed.
    Complete,
    Claimed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    period: u64,
    counts: Vec<u32>,
    claimed: bool,
}

/// Quest progress of one player.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QuestLog(BTreeMap<DefId, Entry>);

impl QuestLog {
    fn entry(&self, q: &Quest, now: u64) -> Option<&Entry> {
        self.0
            .get(&q.id)
            .filter(|e| e.period == q.period(now) && e.counts.len() == q.objectives.len())
    }
    pub fn status(&self, q: &Quest, now: u64) -> QuestStatus {
        match self.entry(q, now) {
            Some(e) if e.claimed => QuestStatus::Claimed,
            Some(e)
                if q.objectives
                    .iter()
                    .zip(&e.counts)
                    .all(|(o, n)| *n >= o.count) =>
            {
                QuestStatus::Complete
            }
            Some(_) => QuestStatus::Active,
            None if q
                .requires
                .iter()
                .any(|r| !self.0.get(r).is_some_and(|e| e.claimed)) =>
            {
                QuestStatus::Locked
            }
            None if q.automatic => QuestStatus::Active,
            None => QuestStatus::Available,
        }
    }
    /// Progress per objective.
    pub fn counts(&self, q: &Quest, now: u64) -> Vec<(u32, u32)> {
        let counts = self
            .entry(q, now)
            .map(|e| e.counts.as_slice())
            .unwrap_or_default();
        q.objectives
            .iter()
            .enumerate()
            .map(|(i, o)| (counts.get(i).copied().unwrap_or(0), o.count))
            .collect()
    }
    pub fn start(&mut self, q: &Quest, now: u64) -> ComfortResult<()> {
        if self.status(q, now) != QuestStatus::Available {
            return Err(ComfortError::conflict("quest cannot be started"));
        }
        self.0.insert(
            q.id.clone(),
            Entry {
                period: q.period(now),
                counts: vec![0; q.objectives.len()],
                claimed: false,
            },
        );
        Ok(())
    }
    pub fn abandon(&mut self, q: &Quest, now: u64) -> ComfortResult<()> {
        if !matches!(
            self.status(q, now),
            QuestStatus::Active | QuestStatus::Complete
        ) {
            return Err(ComfortError::conflict("quest is not active"));
        }
        self.0.remove(&q.id);
        Ok(())
    }

    /// Advances one quest and returns events to publish.
    pub fn observe(
        &mut self,
        q: &Quest,
        player: PlayerId,
        event: &DomainEvent,
        now: u64,
    ) -> Vec<DomainEvent> {
        if self.status(q, now) != QuestStatus::Active {
            return Vec::new();
        }
        if !q
            .objectives
            .iter()
            .any(|o| o.goal.progress(player, event).is_some())
        {
            return Vec::new();
        }
        if self.entry(q, now).is_none() {
            self.0.insert(
                q.id.clone(),
                Entry {
                    period: q.period(now),
                    counts: vec![0; q.objectives.len()],
                    claimed: false,
                },
            );
        }
        let Some(entry) = self.0.get_mut(&q.id) else {
            return Vec::new();
        };
        let mut events = Vec::new();
        for (o, n) in q.objectives.iter().zip(&mut entry.counts) {
            let open = *n < o.count;
            if open {
                match o.goal.progress(player, event) {
                    Some(Progress::Add(k)) => *n = n.saturating_add(k).min(o.count),
                    Some(Progress::Reach(k)) => *n = (*n).max(k.min(o.count)),
                    None => {}
                }
                if *n >= o.count {
                    events.push(DomainEvent::ObjectiveCompleted {
                        player,
                        quest: q.id.clone(),
                        objective: o.id.clone(),
                    });
                }
                // One event never advances two steps of a sequence.
                if q.sequential {
                    break;
                }
            }
        }
        if !events.is_empty() && self.status(q, now) == QuestStatus::Complete {
            events.push(if q.automatic {
                DomainEvent::AchievementUnlocked {
                    player,
                    achievement: q.id.clone(),
                }
            } else {
                DomainEvent::QuestCompleted {
                    player,
                    quest: q.id.clone(),
                }
            });
        }
        events
    }

    /// Reward transaction, or `None` if there is no reward. Execute it, then call
    /// [`Self::mark_claimed`]. The key makes repeated claims harmless.
    pub fn claim(
        &self,
        q: &Quest,
        account: AccountId,
        bag: ContainerId,
        now: u64,
    ) -> ComfortResult<Option<TransactionBuilder>> {
        if self.status(q, now) != QuestStatus::Complete {
            return Err(ComfortError::conflict("quest is not complete"));
        }
        if q.reward.is_empty() {
            return Ok(None);
        }
        let key = q.claim_key(account, now);
        Ok(Some(
            TransactionBuilder::new(&key, "quest reward")?.reward(account, bag, &q.reward),
        ))
    }
    pub fn mark_claimed(&mut self, q: &Quest, now: u64) -> ComfortResult<()> {
        if self.status(q, now) != QuestStatus::Complete {
            return Err(ComfortError::conflict("quest is not complete"));
        }
        if let Some(e) = self.0.get_mut(&q.id) {
            e.claimed = true;
        }
        Ok(())
    }
}

/// The logs of all accounts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QuestLogs(BTreeMap<AccountId, QuestLog>);

impl QuestLogs {
    /// Empty for whoever has not begun anything.
    pub fn of(&self, account: AccountId) -> &QuestLog {
        static NONE: QuestLog = QuestLog(BTreeMap::new());
        self.0.get(&account).unwrap_or(&NONE)
    }
    pub fn log(&mut self, account: AccountId) -> &mut QuestLog {
        self.0.entry(account).or_default()
    }
}

/// ```
/// use kelp_server::gameplay::{Goal, QuestBuilder};
/// # use kelp_server::testing::item;
/// let quest = QuestBuilder::new("first-dig", "First Dig")
///     .objective("dig", "Break 5 soil", Goal::Break(item(2)), 5)
///     .build()?;
/// # Ok::<(), kelp_server::base::ComfortError>(())
/// ```
#[derive(Clone, Debug)]
pub struct QuestBuilder {
    id: String,
    name: String,
    objectives: Vec<(String, String, Goal, u32)>,
    requires: Vec<String>,
    reward: Bundle,
    sequential: bool,
    automatic: bool,
    repeat: Repeat,
}

impl QuestBuilder {
    pub fn new(id: &str, name: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            objectives: Vec::new(),
            requires: Vec::new(),
            reward: Bundle::default(),
            sequential: false,
            automatic: false,
            repeat: Repeat::Never,
        }
    }
    /// Counts from the beginning for every player, without being started.
    pub fn achievement(id: &str, name: &str) -> Self {
        Self {
            automatic: true,
            ..Self::new(id, name)
        }
    }
    pub fn objective(mut self, id: &str, text: &str, goal: Goal, count: u32) -> Self {
        self.objectives.push((id.into(), text.into(), goal, count));
        self
    }
    pub fn reward(mut self, reward: Bundle) -> Self {
        self.reward = reward;
        self
    }
    pub fn after(mut self, quest: &str) -> Self {
        self.requires.push(quest.into());
        self
    }
    pub fn sequential(mut self) -> Self {
        self.sequential = true;
        self
    }
    pub fn daily(mut self, utc_offset_minutes: i16) -> Self {
        self.repeat = Repeat::Daily(utc_offset_minutes);
        self
    }
    pub fn build(self) -> ComfortResult<Quest> {
        let quest = Quest {
            id: DefId::parse(self.id)?,
            name: self.name,
            objectives: self
                .objectives
                .into_iter()
                .map(|(id, text, goal, count)| {
                    Ok(Objective {
                        id: DefId::parse(id)?,
                        text,
                        goal,
                        count,
                    })
                })
                .collect::<ComfortResult<_>>()?,
            reward: self.reward,
            requires: self
                .requires
                .iter()
                .map(DefId::parse)
                .collect::<ComfortResult<_>>()?,
            sequential: self.sequential,
            repeat: self.repeat,
            automatic: self.automatic,
        };
        quest.validate()?;
        Ok(quest)
    }
}
