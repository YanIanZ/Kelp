//! Achievements and collections. A collection is the set of things a player has come by
//! once, not the things they hold now. Moving a thing from one place to another is not
//! coming by it again. Every entry is written down once, with its own key, so a
//! backfill or a restart never pays the same entry twice.
use crate::base::{AccountId, ComfortError, ComfortResult, DefId, ItemId};
use crate::economy::Bundle;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// How many entries one account may keep. Enough for every item and achievement, with
/// room for new ones. Anything past that is refused rather than silently dropped.
pub const MOST_ENTRIES: usize = 2048;
/// How many discoveries one collection may hold.
pub const MOST_DISCOVERIES: usize = 256;

/// Where a thing came from, so two ways of coming by it stay apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Found by breaking, harvesting or fishing.
    Gathered,
    /// Bought from a store or a vending machine.
    Bought,
    /// Got from a mission, an event or a trade.
    Given,
    /// Made in a workshop.
    Crafted,
}

/// One thing a player came by for the first time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Discovery {
    pub item: ItemId,
    pub source: Source,
    /// The first time it came into the player's hands, in server milliseconds.
    pub at: u64,
    /// Set when a record from before collections existed was filled in.
    #[serde(default)]
    pub backfilled: bool,
}

/// What one account has come by and which achievements it has earned.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Collection {
    /// Discoveries of the main collection, keyed by item, each kept once.
    #[serde(default)]
    entries: BTreeMap<u32, Discovery>,
    /// Achievements earned, keyed by their fixed ID.
    #[serde(default)]
    earned: BTreeSet<String>,
    /// Ledger keys already paid for a backfill, so a second run pays nothing.
    #[serde(default)]
    paid: BTreeSet<String>,
}

impl Collection {
    /// Records the first time this account came by an item. Returns true only for the
    /// first time, so the caller pays for it once. Moving an item the account already
    /// has, from a bag to a chest, to a locker or to another bag, returns false.
    pub fn found(&mut self, item: ItemId, source: Source, now: u64) -> ComfortResult<bool> {
        let raw = u32::try_from(item.get())
            .map_err(|_| ComfortError::validation("item id is out of range"))?;
        if self.entries.contains_key(&raw) {
            return Ok(false);
        }
        if self.entries.len() >= MOST_ENTRIES {
            return Err(ComfortError::conflict("the collection is full"));
        }
        self.entries.insert(
            raw,
            Discovery {
                item,
                source,
                at: now,
                backfilled: false,
            },
        );
        Ok(true)
    }

    /// Fills the collection from what the account holds, for records made before
    /// collections existed. Each item is written once with its own key, and an entry
    /// already written is left alone. Returns the entries that are new, which are the
    /// ones whose reward may be paid, and never more than one per item.
    pub fn backfill(
        &mut self,
        held: &[(ItemId, u32)],
        now: u64,
    ) -> ComfortResult<Vec<(ItemId, String)>> {
        let mut added = Vec::new();
        for (item, count) in held {
            if *count == 0 {
                continue;
            }
            if self.has(*item) {
                continue;
            }
            if !self.found(*item, Source::Gathered, now)? {
                continue;
            }
            let key = format!("collection:{}", item.get());
            if self.paid.contains(&key) {
                continue;
            }
            self.paid.insert(key.clone());
            added.push((*item, key));
        }
        Ok(added)
    }

    /// Whether the account has come by this item.
    pub fn has(&self, item: ItemId) -> bool {
        self.entries
            .contains_key(&u32::try_from(item.get()).unwrap_or(0))
    }
    /// How many different things the account has come by.
    pub fn count(&self) -> usize {
        self.entries.len()
    }
    /// Discoveries in the order they were found, newest last.
    pub fn discoveries(&self) -> Vec<&Discovery> {
        let mut all: Vec<&Discovery> = self.entries.values().collect();
        all.sort_by_key(|d| (d.at, d.item.get()));
        all.truncate(MOST_DISCOVERIES);
        all
    }

    /// Earns an achievement once. Returns true only the first time, so the reward is
    /// paid once even after a restart or a second report of the same achievement.
    pub fn earn(&mut self, achievement: &str) -> ComfortResult<bool> {
        DefId::parse(achievement)?;
        if self.earned.contains(achievement) {
            return Ok(false);
        }
        if self.earned.len() >= MOST_ENTRIES {
            return Err(ComfortError::conflict("too many achievements"));
        }
        self.earned.insert(achievement.to_owned());
        Ok(true)
    }
    /// Whether this achievement was earned.
    pub fn earned(&self, achievement: &str) -> bool {
        self.earned.contains(achievement)
    }
    /// Ledger key of the reward for an achievement. Fixed, so it is paid once.
    pub fn reward_key(&self, account: AccountId, achievement: &str) -> String {
        format!("achievement:{}:{}", account.get(), achievement)
    }
    /// Marks an achievement's reward as paid. A record that was stored before the
    /// payment is found by this mark, so a backfill pays nothing a second time.
    pub fn paid(&self, achievement: &str) -> bool {
        self.paid.contains(&format!("achievement:{achievement}"))
    }
    pub fn mark_paid(&mut self, achievement: &str) {
        self.paid.insert(format!("achievement:{achievement}"));
    }
}

/// One achievement: what it takes, and what it pays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Achievement {
    pub id: DefId,
    pub name: String,
    pub about: String,
    /// Items this account must have come by, all of them.
    #[serde(default)]
    pub items: Vec<ItemId>,
    /// How many different items it takes. Zero means just `items`.
    #[serde(default)]
    pub of_count: u32,
    #[serde(default)]
    pub reward: Bundle,
}

impl Achievement {
    /// Whether this account has earned it now.
    pub fn met(&self, collection: &Collection) -> bool {
        if self.items.iter().any(|i| !collection.has(*i)) {
            return false;
        }
        self.of_count == 0 || collection.count() >= self.of_count as usize
    }
    /// Gems the achievement pays, if any.
    pub fn gems(&self) -> u64 {
        self.reward.money.values().copied().sum()
    }
}

/// Collections of all accounts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Collections(BTreeMap<AccountId, Collection>);

impl Collections {
    pub fn of(&self, account: AccountId) -> &Collection {
        static NONE: Collection = Collection {
            entries: BTreeMap::new(),
            earned: BTreeSet::new(),
            paid: BTreeSet::new(),
        };
        self.0.get(&account).unwrap_or(&NONE)
    }
    pub fn collection(&mut self, account: AccountId) -> &mut Collection {
        self.0.entry(account).or_default()
    }
}

/// The achievements every account can earn. Fixed IDs, so a restart or a backfill
/// cannot make a second entry for the same thing.
pub fn achievements() -> Vec<Achievement> {
    let one = |id: &str, name: &str, about: &str, items: Vec<ItemId>| Achievement {
        id: DefId::parse(id).expect("achievement id"),
        name: name.into(),
        about: about.into(),
        items,
        of_count: 0,
        reward: Bundle::default(),
    };
    let of = |id: &str, name: &str, about: &str, of_count: u32, gems: u64| Achievement {
        id: DefId::parse(id).expect("achievement id"),
        name: name.into(),
        about: about.into(),
        items: Vec::new(),
        of_count,
        reward: if gems == 0 {
            Bundle::default()
        } else {
            let credit = crate::base::CurrencyId::parse("credit").expect("credit");
            Bundle::default().money(&credit, gems)
        },
    };
    let item = |raw: u64| ItemId::new(raw).expect("nonzero item");
    vec![
        one(
            "first-seed",
            "First Seed",
            "Come by a seed for the first time.",
            vec![item(3)],
        ),
        one(
            "first-stone",
            "First Stone",
            "Come by stone for the first time.",
            vec![item(2)],
        ),
        one(
            "first-tree",
            "First Tree",
            "Come by wood for the first time.",
            vec![item(10)],
        ),
        of(
            "young-collector",
            "Young Collector",
            "Come by 5 different things.",
            5,
            5,
        ),
    ]
}

/// Earns every achievement the collection now meets, in the fixed order. An
/// achievement is written once; the reward is guarded by its fixed ledger key.
pub fn earned_now(collection: &mut Collection) -> Vec<Achievement> {
    let mut earned = Vec::new();
    for a in achievements() {
        if collection.earned(a.id.as_str()) || !a.met(collection) {
            continue;
        }
        if let Ok(true) = collection.earn(a.id.as_str()) {
            earned.push(a);
        }
    }
    earned
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{account, item};

    #[test]
    fn coming_by_a_thing_once_counts_once_and_moving_it_does_not_count() -> ComfortResult<()> {
        let mut c = Collection::default();
        assert!(c.found(item(3), Source::Gathered, 10)?);
        // The same thing again, by another way, is not a second discovery.
        assert!(!c.found(item(3), Source::Bought, 20)?);
        assert_eq!(c.count(), 1);
        // A thing never seen is new.
        assert!(c.found(item(2), Source::Gathered, 30)?);
        assert_eq!(c.count(), 2);
        let found = c.discoveries();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].item, item(3));
        assert_eq!(found[0].at, 10);
        Ok(())
    }

    #[test]
    fn a_backfill_writes_each_item_once_and_pays_no_reward_twice() -> ComfortResult<()> {
        let mut c = Collection::default();
        let held = [(item(3), 5), (item(2), 1), (item(10), 0)];
        let first = c.backfill(&held, 100)?;
        assert_eq!(first.len(), 2, "the zero count is skipped");
        // A second run finds nothing new and pays nothing.
        let again = c.backfill(&held, 200)?;
        assert!(again.is_empty());
        // A new item is added once, and its key is its own.
        let more = c.backfill(&[(item(3), 9), (item(7), 1)], 300)?;
        assert_eq!(more.len(), 1);
        assert_eq!(more[0].1, "collection:7");
        assert_eq!(c.count(), 3);
        // An item already in the collection is not overwritten by the backfill.
        assert!(!c.discoveries()[0].backfilled);
        Ok(())
    }

    #[test]
    fn an_achievement_is_earned_once_and_its_key_is_fixed() -> ComfortResult<()> {
        let mut c = Collection::default();
        assert!(c.earn("first-seed")?);
        assert!(!c.earn("first-seed")?);
        assert!(c.earned("first-seed"));
        assert_eq!(
            c.reward_key(account(7), "first-seed"),
            "achievement:7:first-seed"
        );
        assert!(c.earn("not a valid id").is_err());
        Ok(())
    }

    #[test]
    fn an_achievement_needs_every_item_and_enough_different_ones() -> ComfortResult<()> {
        let mut c = Collection::default();
        let all = achievements();
        let seed = all.iter().find(|a| a.id.as_str() == "first-seed").unwrap();
        assert!(!seed.met(&c));
        c.found(item(3), Source::Gathered, 1)?;
        assert!(seed.met(&c));
        let young = all
            .iter()
            .find(|a| a.id.as_str() == "young-collector")
            .unwrap();
        for n in [2, 10, 7, 4] {
            c.found(item(n), Source::Gathered, 1)?;
        }
        assert_eq!(c.count(), 5);
        assert!(young.met(&c));
        Ok(())
    }

    #[test]
    fn a_backfill_of_a_stored_record_earns_each_achievement_once() -> ComfortResult<()> {
        let mut c = Collection::default();
        let held = [(item(3), 1), (item(2), 4), (item(10), 2)];
        c.backfill(&held, 50)?;
        let first = earned_now(&mut c);
        let ids: Vec<&str> = first.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["first-seed", "first-stone", "first-tree"]);
        // A second run over the same stored bag earns and pays nothing.
        c.backfill(&held, 60)?;
        assert!(earned_now(&mut c).is_empty());
        // A restart reads the same record back and still earns nothing.
        let json = serde_json::to_string(&c).unwrap();
        let mut again: Collection = serde_json::from_str(&json).unwrap();
        assert!(earned_now(&mut again).is_empty());
        assert!(again.earned("first-seed"));
        Ok(())
    }

    #[test]
    fn a_record_without_the_new_fields_still_reads() -> ComfortResult<()> {
        let old =
            r#"{"entries":{"3":{"item":3,"source":"gathered","at":10}},"earned":[],"paid":[]}"#;
        let mut c: Collection = serde_json::from_str(old).expect("old record reads");
        assert!(c.has(item(3)));
        assert!(earned_now(&mut c)
            .iter()
            .any(|a| a.id.as_str() == "first-seed"));
        Ok(())
    }
}
