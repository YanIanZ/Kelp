use crate::base::{ComfortError, ComfortResult, DefId, TileRect};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Crossing {
    Entered(DefId),
    Left(DefId),
}

/// Named areas that report when a subject enters or leaves. `K` is typically a
/// player or entity ID.
#[derive(Clone, Debug)]
pub struct Triggers<K> {
    areas: BTreeMap<DefId, TileRect>,
    inside: BTreeMap<K, BTreeSet<DefId>>,
}

impl<K> Default for Triggers<K> {
    fn default() -> Self {
        Self {
            areas: BTreeMap::new(),
            inside: BTreeMap::new(),
        }
    }
}

impl<K: Ord> Triggers<K> {
    pub const MAX: usize = 256;

    pub fn add(&mut self, id: DefId, area: TileRect) -> ComfortResult<()> {
        if area.is_empty() || self.areas.len() >= Self::MAX || self.areas.contains_key(&id) {
            return Err(ComfortError::validation(
                "invalid or duplicate trigger area",
            ));
        }
        self.areas.insert(id, area);
        Ok(())
    }
    /// Reports changes since the last update, leaving before entering.
    pub fn update(&mut self, subject: K, body: TileRect) -> Vec<Crossing> {
        let now: BTreeSet<_> = self
            .areas
            .iter()
            .filter(|(_, a)| a.intersects(&body))
            .map(|(id, _)| id.clone())
            .collect();
        let before = self.inside.remove(&subject).unwrap_or_default();
        let left = before.difference(&now).cloned().map(Crossing::Left);
        let entered = now.difference(&before).cloned().map(Crossing::Entered);
        let crossings = left.chain(entered).collect();
        if !now.is_empty() {
            self.inside.insert(subject, now);
        }
        crossings
    }
    /// Forgets a subject and reports the areas it was in.
    pub fn remove(&mut self, subject: &K) -> Vec<Crossing> {
        self.inside
            .remove(subject)
            .into_iter()
            .flatten()
            .map(Crossing::Left)
            .collect()
    }
}
