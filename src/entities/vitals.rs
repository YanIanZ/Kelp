use crate::base::{ComfortError, ComfortResult};
use serde::{Deserialize, Serialize};

/// Health of a player, creature or object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vitals {
    health: u32,
    max: u32,
    /// Damage is ignored until this time.
    safe_until: u64,
    /// One point of health per period. Zero disables regeneration.
    regeneration_ms: u64,
    /// Start of the current regeneration period.
    since: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Already dead or recently hit.
    Ignored,
    Hurt {
        left: u32,
    },
    /// Reported exactly once per life.
    Killed,
}

impl Vitals {
    pub fn new(max: u32, regeneration_ms: u64, now: u64) -> ComfortResult<Self> {
        if max == 0 || max > 1_000_000 {
            return Err(ComfortError::validation("health must be 1 to 1000000"));
        }
        Ok(Self {
            health: max,
            max,
            safe_until: 0,
            regeneration_ms,
            since: now,
        })
    }
    pub fn max(&self) -> u32 {
        self.max
    }
    pub fn is_alive(&self) -> bool {
        self.health > 0
    }
    /// Including health regenerated since the last hit.
    pub fn health(&self, now: u64) -> u32 {
        self.settled(now).health
    }
    fn settled(mut self, now: u64) -> Self {
        if self.health == 0 || self.health == self.max || self.regeneration_ms == 0 {
            self.since = self.since.max(now);
            return self;
        }
        let gained = now.saturating_sub(self.since) / self.regeneration_ms;
        let missing = u64::from(self.max - self.health);
        // Fits, because the gain is limited to the missing health.
        self.health += gained.min(missing) as u32;
        // The unfinished period counts towards the next point.
        self.since = self
            .since
            .saturating_add(gained.saturating_mul(self.regeneration_ms));
        self
    }
    /// Applies damage and protects from more for `safe_ms`, so that one lava
    /// tile does not kill within a few ticks.
    pub fn damage(&mut self, amount: u32, safe_ms: u64, now: u64) -> Hit {
        if !self.is_alive() || now < self.safe_until || amount == 0 {
            return Hit::Ignored;
        }
        *self = self.settled(now);
        self.health = self.health.saturating_sub(amount);
        self.safe_until = now.saturating_add(safe_ms);
        if self.health == 0 {
            Hit::Killed
        } else {
            Hit::Hurt { left: self.health }
        }
    }
    /// Returns the health gained. The dead must be revived instead.
    pub fn heal(&mut self, amount: u32, now: u64) -> u32 {
        if !self.is_alive() {
            return 0;
        }
        *self = self.settled(now);
        let gained = amount.min(self.max - self.health);
        self.health += gained;
        gained
    }
    /// Full health, protected for a moment. Fails while still alive.
    pub fn revive(&mut self, safe_ms: u64, now: u64) -> ComfortResult<()> {
        if self.is_alive() {
            return Err(ComfortError::conflict("still alive"));
        }
        self.health = self.max;
        self.safe_until = now.saturating_add(safe_ms);
        self.since = now;
        Ok(())
    }
    /// Changes the maximum, keeping the share of health and never killing.
    pub fn set_max(&mut self, max: u32, now: u64) -> ComfortResult<()> {
        let fresh = Self::new(max, self.regeneration_ms, now)?;
        *self = self.settled(now);
        if self.is_alive() {
            let share = u64::from(self.health) * u64::from(max) / u64::from(self.max);
            self.health = (share as u32).max(1);
        }
        self.max = fresh.max;
        Ok(())
    }
}
