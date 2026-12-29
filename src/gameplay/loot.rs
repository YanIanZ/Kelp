use crate::base::{
    ComfortError, ComfortResult, DefId, GameRng, ItemId, Probability, WeightedTable,
};
use crate::economy::Bundle;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LootEntry {
    /// `None` is an empty draw.
    pub item: Option<ItemId>,
    pub weight: u32,
    pub count: (u32, u32),
}

/// Used for drops, harvests, fishing, chests and rewards.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LootTable {
    pub id: DefId,
    /// Number of weighted draws.
    pub draws: (u8, u8),
    #[serde(default)]
    pub entries: Vec<LootEntry>,
    /// Independent chances in addition to the draws.
    #[serde(default)]
    pub bonus: Vec<(Probability, ItemId, u32)>,
}

impl LootTable {
    pub fn validate(&self) -> ComfortResult<()> {
        let range = |(a, b): (u32, u32)| a <= b && a > 0 && b <= 10_000;
        let weight: u64 = self.entries.iter().map(|e| u64::from(e.weight)).sum();
        let ok = self.draws.0 <= self.draws.1
            && (self.draws.1 == 0 || weight > 0)
            && self.entries.iter().all(|e| range(e.count))
            && self.bonus.iter().all(|b| range((b.2, b.2)));
        if ok {
            Ok(())
        } else {
            Err(ComfortError::validation(format!(
                "loot table {} is invalid",
                self.id
            )))
        }
    }
    pub fn items(&self) -> impl Iterator<Item = ItemId> + '_ {
        self.entries
            .iter()
            .filter_map(|e| e.item)
            .chain(self.bonus.iter().map(|b| b.1))
    }
    pub fn roll(&self, rng: &mut GameRng) -> ComfortResult<Bundle> {
        let mut out = Bundle::default();
        let draws = rng.range(i32::from(self.draws.0)..=i32::from(self.draws.1));
        if draws > 0 {
            let table = WeightedTable::new(self.entries.iter().map(|e| (e.weight, e)))?;
            for _ in 0..draws {
                let e = *table.pick(rng);
                let count = e.count.0 + rng.below(u64::from(e.count.1 - e.count.0) + 1) as u32;
                if let Some(item) = e.item {
                    out = out.item(item, count);
                }
            }
        }
        for (chance, item, count) in &self.bonus {
            if rng.chance(*chance) {
                out = out.item(*item, *count);
            }
        }
        Ok(out)
    }
    /// Share of draws that produce `item`.
    pub fn odds(&self, item: ItemId) -> Probability {
        let weight = |f: &dyn Fn(&LootEntry) -> bool| -> u64 {
            self.entries
                .iter()
                .filter(|e| f(e))
                .map(|e| u64::from(e.weight))
                .sum()
        };
        let total = weight(&|_| true).max(1);
        Probability::from_ppm((weight(&|e| e.item == Some(item)) * 1_000_000 / total) as u32)
            .unwrap_or(Probability::ONE)
    }
}

#[derive(Clone, Debug)]
pub struct LootTableBuilder {
    id: String,
    draws: (u8, u8),
    entries: Vec<LootEntry>,
    bonus: Vec<(Probability, ItemId, u32)>,
}

impl LootTableBuilder {
    /// One draw unless changed.
    pub fn new(id: &str) -> Self {
        Self {
            id: id.into(),
            draws: (1, 1),
            entries: Vec::new(),
            bonus: Vec::new(),
        }
    }
    pub fn draws(mut self, min: u8, max: u8) -> Self {
        self.draws = (min, max);
        self
    }
    pub fn item(mut self, weight: u32, item: ItemId, min: u32, max: u32) -> Self {
        self.entries.push(LootEntry {
            item: Some(item),
            weight,
            count: (min, max),
        });
        self
    }
    pub fn nothing(mut self, weight: u32) -> Self {
        self.entries.push(LootEntry {
            item: None,
            weight,
            count: (1, 1),
        });
        self
    }
    pub fn bonus(mut self, chance: Probability, item: ItemId, count: u32) -> Self {
        self.bonus.push((chance, item, count));
        self
    }
    pub fn build(self) -> ComfortResult<LootTable> {
        let table = LootTable {
            id: DefId::parse(self.id)?,
            draws: self.draws,
            entries: self.entries,
            bonus: self.bonus,
        };
        table.validate()?;
        Ok(table)
    }
}
