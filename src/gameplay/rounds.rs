use crate::base::{ComfortError, ComfortResult, PlayerId};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundPhase {
    Waiting,
    /// Players can no longer join. Play begins at the given time.
    Countdown {
        until: u64,
    },
    Running {
        until: u64,
    },
    Finished,
}

#[derive(Clone, Copy, Debug)]
pub struct RoundRules {
    pub min_players: usize,
    pub max_players: usize,
    pub countdown_ms: u64,
    pub length_ms: u64,
}

/// Lifecycle and scores of one minigame round.
#[derive(Clone, Debug)]
pub struct Round {
    rules: RoundRules,
    phase: RoundPhase,
    scores: BTreeMap<PlayerId, u64>,
}

impl Round {
    pub fn new(rules: RoundRules) -> ComfortResult<Self> {
        if rules.min_players == 0 || rules.min_players > rules.max_players || rules.length_ms == 0 {
            return Err(ComfortError::validation("invalid round rules"));
        }
        Ok(Self {
            rules,
            phase: RoundPhase::Waiting,
            scores: BTreeMap::new(),
        })
    }
    pub fn phase(&self) -> RoundPhase {
        self.phase
    }
    pub fn join(&mut self, player: PlayerId) -> ComfortResult<()> {
        if self.phase != RoundPhase::Waiting || self.scores.len() >= self.rules.max_players {
            return Err(ComfortError::conflict("round is not open"));
        }
        self.scores.entry(player).or_insert(0);
        Ok(())
    }
    /// A round that loses too many players ends or returns to waiting.
    pub fn leave(&mut self, player: PlayerId) {
        self.scores.remove(&player);
        if self.scores.len() < self.rules.min_players {
            self.phase = match self.phase {
                RoundPhase::Countdown { .. } => RoundPhase::Waiting,
                RoundPhase::Running { .. } => RoundPhase::Finished,
                other => other,
            };
        }
    }
    /// Advances time and returns the new phase if it changed.
    pub fn update(&mut self, now: u64) -> Option<RoundPhase> {
        let next = match self.phase {
            RoundPhase::Waiting if self.scores.len() >= self.rules.min_players => {
                RoundPhase::Countdown {
                    until: now.saturating_add(self.rules.countdown_ms),
                }
            }
            RoundPhase::Countdown { until } if now >= until => RoundPhase::Running {
                until: now.saturating_add(self.rules.length_ms),
            },
            RoundPhase::Running { until } if now >= until => RoundPhase::Finished,
            _ => return None,
        };
        self.phase = next;
        Some(next)
    }
    pub fn score(&mut self, player: PlayerId, points: u64) -> ComfortResult<u64> {
        if !matches!(self.phase, RoundPhase::Running { .. }) {
            return Err(ComfortError::conflict("round is not running"));
        }
        let score = self
            .scores
            .get_mut(&player)
            .ok_or_else(|| ComfortError::not_found("player is not in the round"))?;
        *score = score.saturating_add(points);
        Ok(*score)
    }
    /// Highest first. Ties are in player order.
    pub fn standings(&self) -> Vec<(PlayerId, u64)> {
        let mut all: Vec<_> = self.scores.iter().map(|(p, s)| (*p, *s)).collect();
        all.sort_by_key(|(p, s)| (std::cmp::Reverse(*s), *p));
        all
    }
}
