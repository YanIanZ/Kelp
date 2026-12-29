use crate::base::{
    schema::Schema, AccountId, ComfortError, ComfortResult, ContainerId, Cooldowns, DefId,
    PlayerId, SessionId, Vec2, WorldId,
};
use crate::effects::{ActiveEffects, EffectRegistry, Stat};
use crate::text::{Language, TextRules};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const SCHEMA: Schema = Schema {
    kind: "kelp-player",
    migrations: &[],
    max_bytes: 1024 * 1024,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub world: WorldId,
    pub position: Vec2,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerSettings {
    pub language: Language,
    pub private_messages: bool,
    pub friend_requests: bool,
    pub show_online: bool,
}
impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            language: DefId::parse("en").expect("literal language"),
            private_messages: true,
            friend_requests: true,
            show_online: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub skin: u8,
    pub hair: u8,
    pub title: Option<String>,
}

/// Experience towards level `n + 1` is `100 * n`, for a total quadratic curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progression {
    pub level: u32,
    pub experience: u64,
}
impl Default for Progression {
    fn default() -> Self {
        Self {
            level: 1,
            experience: 0,
        }
    }
}
impl Progression {
    pub const MAX_LEVEL: u32 = 200;

    /// `None` at the highest level.
    pub fn needed(self) -> Option<u64> {
        (self.level < Self::MAX_LEVEL).then(|| 100 * u64::from(self.level))
    }
    /// Returns the number of levels gained. Experience stops at the top level.
    pub fn add(&mut self, amount: u64) -> u32 {
        let before = self.level;
        self.experience = self.experience.saturating_add(amount);
        while let Some(needed) = self.needed().filter(|n| self.experience >= *n) {
            self.experience -= needed;
            self.level += 1;
        }
        if self.needed().is_none() {
            self.experience = 0;
        }
        self.level - before
    }
}

/// Persistent part of a player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerSnapshot {
    pub account: AccountId,
    pub name: String,
    pub created_at: u64,
    pub last_seen: u64,
    pub settings: PlayerSettings,
    pub appearance: Appearance,
    pub progression: Progression,
    pub statistics: BTreeMap<DefId, u64>,
    pub effects: ActiveEffects,
    pub backpack: ContainerId,
    pub equipment: ContainerId,
    /// Where to return after a restart.
    pub location: Option<Location>,
}

impl PlayerSnapshot {
    pub fn new(
        account: AccountId,
        name: &str,
        backpack: ContainerId,
        equipment: ContainerId,
        now: u64,
    ) -> ComfortResult<Self> {
        let snapshot = Self {
            account,
            name: name.into(),
            created_at: now,
            last_seen: now,
            settings: PlayerSettings::default(),
            appearance: Appearance::default(),
            progression: Progression::default(),
            statistics: BTreeMap::new(),
            effects: ActiveEffects::default(),
            backpack,
            equipment,
            location: None,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }
    pub fn validate(&self) -> ComfortResult<()> {
        let name = TextRules {
            ascii: true,
            ..TextRules::line(1, 24)
        };
        name.check(&self.name)?;
        let p = self.progression;
        if self.name.trim() != self.name
            || !(1..=Progression::MAX_LEVEL).contains(&p.level)
            || p.experience >= p.needed().unwrap_or(1)
            || self
                .location
                .as_ref()
                .is_some_and(|l| !l.position.is_finite())
        {
            return Err(ComfortError::validation("player record is inconsistent"));
        }
        Ok(())
    }
    pub fn to_json(&self) -> ComfortResult<Vec<u8>> {
        SCHEMA.encode(self)
    }
    pub fn from_json(bytes: &[u8]) -> ComfortResult<Self> {
        let snapshot: Self = SCHEMA.decode(bytes)?;
        snapshot.validate()?;
        Ok(snapshot)
    }
}

/// Connected player.
#[derive(Debug)]
pub struct Player {
    pub(super) id: PlayerId,
    pub(super) session: SessionId,
    pub(super) data: PlayerSnapshot,
    pub(super) location: Option<Location>,
    pub(super) saved: Option<PlayerSnapshot>,
    /// Per-action cooldowns. Not persisted.
    pub cooldowns: Cooldowns<DefId>,
}

impl Player {
    pub fn id(&self) -> PlayerId {
        self.id
    }
    pub fn session(&self) -> SessionId {
        self.session
    }
    pub fn account(&self) -> AccountId {
        self.data.account
    }
    pub fn name(&self) -> &str {
        &self.data.name
    }
    pub fn location(&self) -> Option<&Location> {
        self.location.as_ref()
    }
    pub fn data(&self) -> &PlayerSnapshot {
        &self.data
    }
    pub fn settings_mut(&mut self) -> &mut PlayerSettings {
        &mut self.data.settings
    }
    pub fn appearance_mut(&mut self) -> &mut Appearance {
        &mut self.data.appearance
    }
    pub fn effects_mut(&mut self) -> &mut ActiveEffects {
        &mut self.data.effects
    }
    /// Applies active experience modifiers. Returns levels gained.
    pub fn grant_experience(
        &mut self,
        amount: u64,
        effects: &EffectRegistry,
        now: u64,
    ) -> ComfortResult<u32> {
        let percent = self
            .data
            .effects
            .percent(effects, Stat::ExperienceGain, now);
        let amount = crate::base::num::scale(amount, u64::from(percent), 100)?;
        Ok(self.data.progression.add(amount))
    }
    pub fn count(&mut self, statistic: &DefId, amount: u64) -> u64 {
        let value = self.data.statistics.entry(statistic.clone()).or_default();
        *value = value.saturating_add(amount);
        *value
    }
}
