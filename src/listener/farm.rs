//! Seeds and trees. A tree is a tile with the time it was planted, so it needs no timer and
//! grows while the server is down. Every number comes from the item file or from Wureta.
use super::ledger::{Extra, Left, Plant};
use super::signs::Attachment;
use crate::base::{GameRng, Seed};
use crate::entities::{coins, GEMS};
use crate::worlds::TILE;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};

/// What an item file says about a seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Kind {
    pub seconds: u32,
    /// Of the block that grows.
    pub rarity: u8,
    /// Two seeds that make this one when they are planted together.
    pub parents: Option<(u32, u32)>,
}

pub(super) struct Farm {
    seeds: BTreeMap<u32, Kind>,
    rng: GameRng,
}

/// Flag of a tile with a tree.
const SPROUT: u32 = 0x0010_0000;

/// Most gems in a ripe tree. Wureta has a table that follows the rarity closely. Blocks leave
/// none, because they are never lost: placing and breaking one would pay for ever.
fn most_gems(rarity: u8) -> u64 {
    u64::from(rarity / 4).max(1)
}

impl Farm {
    pub fn new(seeds: BTreeMap<u32, Kind>) -> Self {
        // Players must not be able to compute what the next block will drop.
        let secret = std::hash::RandomState::new().build_hasher().finish();
        Self {
            seeds,
            rng: Seed(secret).rng(),
        }
    }
    pub fn is_seed(&self, raw: u32) -> bool {
        self.seeds.contains_key(&raw)
    }

    /// A number that players cannot know, below `n`.
    pub fn below(&mut self, n: u64) -> u64 {
        self.rng.below(n)
    }

    fn roll(&mut self, percent: u64) -> bool {
        self.rng.below(100) < percent
    }

    /// What a broken block leaves: itself, and sometimes its seed.
    pub fn broken(&mut self, block: u32) -> Vec<(u32, u32)> {
        let mut gains = vec![(block, 1)];
        if let Some(kind) = self.seeds.get(&(block + 1)) {
            let chance = 38u64.saturating_sub(u64::from(kind.rarity) / 8).max(21);
            if self.roll(chance) {
                gains.push((block + 1, 1));
            }
        }
        gains
    }

    /// Lets things fall where a tile was, not all on the same spot.
    pub fn scatter(&mut self, goods: Vec<(u32, u32)>, (x, y): (u32, u32)) -> Vec<Left> {
        let mut place = |tile: u32| tile * TILE + self.rng.below(17) as u32;
        let fall = |(raw, count)| Left {
            raw,
            count,
            at: (place(x), place(y)),
        };
        goods.into_iter().map(fall).collect()
    }

    /// Experience for a block that was broken or a fruit that was plucked.
    pub fn experience(&self, block: u32) -> u64 {
        let kind = self.seeds.get(&(block + 1));
        kind.map_or(0, |k| u64::from(k.rarity) / 5).max(1)
    }

    /// What a tree leaves that was broken before it was ripe.
    pub fn uprooted(&mut self, seed: u32) -> Vec<(u32, u32)> {
        match self.roll(50) {
            true => vec![(seed, 1)],
            false => vec![],
        }
    }

    pub fn harvested(&mut self, seed: u32, plant: Plant) -> Vec<(u32, u32)> {
        let most = u64::from(plant.fruit.clamp(1, 4));
        let fruit = 1 + self.rng.below(most) as u32 + u32::from(self.roll(2));
        let mut gains = vec![(seed - 1, fruit)];
        if self.roll(21) {
            gains.push((seed, 1));
        }
        let rarity = self.seeds.get(&seed).map_or(0, |k| k.rarity);
        let gems = self.rng.below(most_gems(rarity) + 1) as u32;
        gains.extend(coins(gems).into_iter().map(|n| (GEMS.get() as u32, n)));
        gains
    }

    pub fn planted(&mut self, seed: u32, now: u64) -> Extra {
        Extra {
            // The tree that a seed is mixed with is used up.
            leaves: Some(vec![]),
            spends: Some(seed),
            plant: Some(Plant {
                at: now,
                fruit: 1 + self.rng.below(4) as u8,
                spliced: false,
            }),
            words: None,
        }
    }

    /// The seed that grows if `added` is planted on a tree of `there`.
    pub fn spliced(&self, there: u32, added: u32) -> Option<u32> {
        let fits = |k: &Kind| {
            k.parents
                .is_some_and(|p| p == (there, added) || p == (added, there))
        };
        self.seeds
            .iter()
            .find(|(_, k)| fits(k))
            .map(|(raw, _)| *raw)
    }

    fn age(&self, seed: u32, plant: Plant, now: u64) -> (u32, u32) {
        let whole = self.seeds.get(&seed).map_or(0, |k| k.seconds);
        let age = now.saturating_sub(plant.at) / 1000;
        (age.min(whole.into()) as u32, whole)
    }
    /// Seconds until a tree is ripe. Zero if it is.
    pub fn left(&self, seed: u32, plant: Plant, now: u64) -> u32 {
        let (age, whole) = self.age(seed, plant, now);
        whole - age
    }
    /// What clients need to draw a tree.
    pub fn sprout(&self, seed: u32, plant: Plant, now: u64) -> Attachment {
        let age = self.age(seed, plant, now).0.to_le_bytes();
        let bytes = vec![4, age[0], age[1], age[2], age[3], plant.fruit];
        (SPROUT, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn farm() -> Farm {
        let kind = |seconds, rarity, parents| Kind {
            seconds,
            rarity,
            parents,
        };
        Farm::new(
            [
                (3, kind(31, 1, None)),
                (11, kind(31, 1, None)),
                (17, kind(68, 2, Some((3, 11)))),
                (187, kind(43_925, 200, Some((183, 61)))),
            ]
            .into(),
        )
    }
    const PLANT: Plant = Plant {
        at: 10_000,
        fruit: 4,
        spliced: false,
    };

    #[test]
    fn trees_ripen_by_the_clock_and_never_by_a_clock_that_runs_back() {
        let f = farm();
        assert_eq!(f.left(3, PLANT, 10_000), 31);
        assert_eq!(f.left(3, PLANT, 40_999), 1);
        assert_eq!(f.left(3, PLANT, 41_000), 0);
        assert_eq!((f.left(3, PLANT, 0), f.left(3, PLANT, u64::MAX)), (31, 0));
        assert_eq!(
            f.sprout(3, PLANT, u64::MAX),
            (0x10_0000, vec![4, 31, 0, 0, 0, 4])
        );
    }

    #[test]
    fn two_seeds_splice_in_any_order_and_strangers_do_not() {
        let f = farm();
        assert_eq!((f.spliced(3, 11), f.spliced(11, 3)), (Some(17), Some(17)));
        assert_eq!((f.spliced(3, 3), f.spliced(17, 3)), (None, None));
    }

    #[test]
    fn rewards_stay_in_their_bounds_and_near_their_chance() {
        let mut f = farm();
        const N: u32 = 20_000;
        let (mut seeds, mut found) = ([0u32; 4], [0u32; 2]);
        for _ in 0..N {
            for (n, block) in [(0, 2), (1, 186)] {
                let gains = f.broken(block);
                assert_eq!(gains[0], (block, 1));
                seeds[n] += gains.len() as u32 - 1;
            }
            let ripe = f.harvested(3, PLANT);
            assert!(ripe[0].0 == 2 && (1..=5).contains(&ripe[0].1));
            seeds[2] += u32::from(ripe.iter().any(|(raw, _)| *raw == 3));
            let gems = |tree: &[(u32, u32)]| -> u32 {
                let gems = tree.iter().filter(|(raw, _)| *raw == 112);
                gems.map(|(_, n)| n).sum()
            };
            found[0] += gems(&ripe);
            let rare = gems(&f.harvested(187, PLANT));
            assert!(gems(&ripe) <= 1 && rare <= 50);
            found[1] += rare;
            seeds[3] += f.uprooted(3).len() as u32;
        }
        for (got, percent) in seeds.into_iter().zip([38, 21, 21, 50]) {
            let wanted = N * percent / 100;
            assert!(got.abs_diff(wanted) < N / 50, "{got} instead of {wanted}");
        }
        // Half a gem and 25 gems on average.
        assert!(found[0].abs_diff(N / 2) < N / 50 && found[1].abs_diff(N * 25) < N);
        assert_eq!((f.experience(2), f.experience(186)), (1, 40));
        // Without an item file nothing is a seed.
        assert_eq!(Farm::new(BTreeMap::new()).broken(2), [(2, 1)]);
    }
}
