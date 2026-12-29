use crate::base::{ComfortError, ComfortResult, DefId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Value an effect can change, in percentage points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stat {
    WalkSpeed,
    JumpHeight,
    BreakSpeed,
    ExperienceGain,
    DamageTaken,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectDuration {
    Milliseconds(u64),
    Permanent,
}

/// What happens when an active effect is applied again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stacking {
    /// Restart the duration.
    Refresh,
    /// Add the duration to what remains, up to a total.
    Extend {
        max_ms: u64,
    },
    /// Increase strength up to a level and restart the duration.
    Intensify {
        max: u8,
    },
    Reject,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectDefinition {
    pub id: DefId,
    pub name: String,
    pub duration: EffectDuration,
    pub stacking: Stacking,
    /// Change per level.
    #[serde(default)]
    pub modifiers: BTreeMap<Stat, i16>,
    #[serde(default)]
    pub harmful: bool,
    /// Particle or screen effect.
    #[serde(default)]
    pub visual: Option<String>,
}

impl EffectDefinition {
    pub fn new(id: &str, name: &str, duration: EffectDuration) -> ComfortResult<Self> {
        Ok(Self {
            id: DefId::parse(id)?,
            name: name.into(),
            duration,
            stacking: Stacking::Refresh,
            modifiers: BTreeMap::new(),
            harmful: false,
            visual: None,
        })
    }
    pub fn modify(mut self, stat: Stat, percent: i16) -> Self {
        self.modifiers.insert(stat, percent);
        self
    }
    pub fn stacking(mut self, stacking: Stacking) -> Self {
        self.stacking = stacking;
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct EffectRegistry(BTreeMap<DefId, EffectDefinition>);

impl EffectRegistry {
    pub fn register(&mut self, e: EffectDefinition) -> ComfortResult<()> {
        let valid = match (e.duration, e.stacking) {
            (EffectDuration::Milliseconds(0), _) | (_, Stacking::Intensify { max: 0 }) => false,
            (EffectDuration::Permanent, Stacking::Extend { .. }) => false,
            (EffectDuration::Milliseconds(d), Stacking::Extend { max_ms }) => max_ms >= d,
            _ => true,
        };
        if !valid || e.modifiers.values().any(|m| !(-100..=1000).contains(m)) {
            return Err(ComfortError::validation(format!(
                "effect {} has invalid settings",
                e.id
            )));
        }
        if self.0.contains_key(&e.id) {
            return Err(ComfortError::conflict(format!("duplicate effect {}", e.id)));
        }
        self.0.insert(e.id.clone(), e);
        Ok(())
    }
    pub fn get(&self, id: &DefId) -> ComfortResult<&EffectDefinition> {
        self.0
            .get(id)
            .ok_or_else(|| ComfortError::not_found(format!("effect {id}")))
    }
    pub fn ids(&self) -> impl Iterator<Item = &DefId> {
        self.0.keys()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Active {
    level: u8,
    /// `None` is permanent.
    until: Option<u64>,
}

/// Effects on one player or entity.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ActiveEffects(BTreeMap<DefId, Active>);

impl ActiveEffects {
    pub fn apply(&mut self, effect: &EffectDefinition, now: u64) -> ComfortResult<()> {
        let fresh = match effect.duration {
            EffectDuration::Milliseconds(ms) => Some(now.saturating_add(ms)),
            EffectDuration::Permanent => None,
        };
        let next = match (self.current(&effect.id, now), effect.stacking) {
            (None, _) => Active {
                level: 1,
                until: fresh,
            },
            (Some(old), Stacking::Refresh) => Active {
                until: fresh,
                ..old
            },
            (Some(old), Stacking::Extend { max_ms }) => Active {
                until: old.until.zip(fresh).map(|(old, fresh)| {
                    (old.saturating_add(fresh - now)).min(now.saturating_add(max_ms))
                }),
                ..old
            },
            (Some(old), Stacking::Intensify { max }) => Active {
                level: old.level.saturating_add(1).min(max),
                until: fresh,
            },
            (Some(_), Stacking::Reject) => {
                return Err(ComfortError::conflict("effect is already active"))
            }
        };
        self.0.insert(effect.id.clone(), next);
        Ok(())
    }
    fn current(&self, id: &DefId, now: u64) -> Option<Active> {
        self.0
            .get(id)
            .copied()
            .filter(|a| a.until.is_none_or(|t| now < t))
    }
    pub fn level(&self, id: &DefId, now: u64) -> u8 {
        self.current(id, now).map_or(0, |a| a.level)
    }
    /// `None` if inactive or permanent.
    pub fn remaining(&self, id: &DefId, now: u64) -> Option<u64> {
        Some(self.current(id, now)?.until? - now)
    }
    pub fn remove(&mut self, id: &DefId) -> bool {
        self.0.remove(id).is_some()
    }
    /// Removes and returns ended effects.
    pub fn expire(&mut self, now: u64) -> Vec<DefId> {
        let ended: Vec<_> = self
            .0
            .iter()
            .filter(|(_, a)| a.until.is_some_and(|t| now >= t))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &ended {
            self.0.remove(id);
        }
        ended
    }
    /// Combined percentage for a stat: 100 is normal and the minimum is 0.
    pub fn percent(&self, registry: &EffectRegistry, stat: Stat, now: u64) -> u32 {
        let sum: i32 = self
            .0
            .keys()
            .filter_map(|id| Some((self.current(id, now)?, registry.get(id).ok()?)))
            .map(|(a, e)| {
                i32::from(a.level) * i32::from(e.modifiers.get(&stat).copied().unwrap_or(0))
            })
            .sum();
        (100 + sum).max(0) as u32
    }
}
