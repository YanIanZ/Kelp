use crate::base::{ComfortError, ComfortResult, DefId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Time-limited event that enables quests and changes experience gain.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameEvent {
    pub id: DefId,
    pub name: String,
    /// Unix milliseconds. The end is exclusive.
    pub starts_at: u64,
    pub ends_at: u64,
    #[serde(default)]
    pub quests: BTreeSet<DefId>,
    #[serde(default = "normal")]
    pub experience_percent: u16,
}
fn normal() -> u16 {
    100
}

impl GameEvent {
    pub fn new(id: &str, name: &str, starts_at: u64, ends_at: u64) -> ComfortResult<Self> {
        let event = Self {
            id: DefId::parse(id)?,
            name: name.into(),
            starts_at,
            ends_at,
            quests: BTreeSet::new(),
            experience_percent: 100,
        };
        event.validate()?;
        Ok(event)
    }
    pub fn quest(mut self, id: DefId) -> Self {
        self.quests.insert(id);
        self
    }
    pub fn experience(mut self, percent: u16) -> Self {
        self.experience_percent = percent;
        self
    }
    pub fn is_active(&self, now: u64) -> bool {
        (self.starts_at..self.ends_at).contains(&now)
    }
    pub fn validate(&self) -> ComfortResult<()> {
        if self.starts_at >= self.ends_at || self.experience_percent > 1000 {
            return Err(ComfortError::validation(format!(
                "event {} is invalid",
                self.id
            )));
        }
        Ok(())
    }
}
