//! Seeds and trees. A tree is a tile with the time it was planted, so it needs no timer and
//! grows while the server is down. Every number comes from the item file or from Wureta.
use super::ledger::{Extra, Left, Plant};
use super::providers::{self, WAITING};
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
    /// The block always comes back when it is broken, and leaves nothing else.
    pub returns: bool,
    /// The block never leaves its seed.
    pub seedless: bool,
    /// Trees carry many, see [`super::farmables`].
    pub farmable: bool,
}

pub(super) struct Farm {
    seeds: BTreeMap<u32, Kind>,
    /// Seconds in which clients draw each provider getting ready.
    providers: BTreeMap<u32, u32>,
    rng: GameRng,
}

/// Flag of a tile with a tree.
const SPROUT: u32 = 0x0010_0000;
/// Flag of a tile with a provider.
const PROVIDES: u32 = 0x0001_0000;

/// Percent of the broken blocks that come back, of those with any gems in them.
const BACK: u64 = 8;

/// Most gems in a ripe tree or a broken block. Wureta has a table that follows the rarity closely.
fn most_gems(rarity: u8) -> u64 {
    u64::from(rarity / 4).max(1)
}
/// Percent of the broken blocks that leave a seed.
fn seed_chance(kind: Kind) -> u64 {
    match kind {
        // Of these a tree carries so many that fewer seeds are enough to go on.
        Kind {
            farmable: true,
            rarity: ..=29,
            ..
        } => 31,
        _ => 38u64.saturating_sub(u64::from(kind.rarity) / 8).max(21),
    }
}
/// What the gems of ten blocks can be worth on average, rounded up. Whoever sells blocks for
/// less would pay players for breaking them.
pub(super) fn worth_of_ten(rarity: u8) -> u16 {
    5 * most_gems(rarity) as u16
}

impl Farm {
    pub fn new(seeds: BTreeMap<u32, Kind>) -> Self {
        // Players must not be able to compute what the next block will drop.
        let secret = std::hash::RandomState::new().build_hasher().finish();
        Self {
            seeds,
            providers: BTreeMap::new(),
            rng: Seed(secret).rng(),
        }
    }
    pub fn with(self, providers: BTreeMap<u32, u32>) -> Self {
        Self { providers, ..self }
    }
    pub fn provides(&self, raw: u32) -> bool {
        self.providers.contains_key(&raw)
    }
    pub fn is_seed(&self, raw: u32) -> bool {
        self.seeds.contains_key(&raw)
    }

    /// Of a block or its seed, if it can be planted.
    pub fn rarity(&self, raw: u32) -> Option<u8> {
        let kind = self.seeds.get(&raw).or_else(|| self.seeds.get(&(raw + 1)));
        kind.map(|k| k.rarity)
    }

    /// Whether a broken block ever leaves its seed.
    pub fn leaves_seeds(&self, block: u32) -> bool {
        let kind = self.seeds.get(&(block + 1));
        kind.is_some_and(|k| !k.returns && !k.seedless)
    }

    /// A number that players cannot know, below `n`.
    pub fn below(&mut self, n: u64) -> u64 {
        self.rng.below(n)
    }

    fn roll(&mut self, percent: u64) -> bool {
        self.rng.below(100) < percent
    }

    /// What a broken block leaves: seldom itself, or else its seed, or else gems, or nothing.
    /// Without an item file nothing is known about it, so it comes back.
    pub fn broken(&mut self, block: u32) -> Vec<(u32, u32)> {
        let kind = self.seeds.get(&(block + 1)).copied();
        let Some(kind) = kind.filter(|k| !k.returns) else {
            return vec![(block, 1)];
        };
        let gems = self.rng.below(most_gems(kind.rarity) + 1) as u32;
        let seed = self.roll(seed_chance(kind)) && !kind.seedless;
        if gems > 0 && self.roll(BACK) {
            vec![(block, 1)]
        } else if seed {
            vec![(block + 1, 1)]
        } else {
            Self::gems(gems).collect()
        }
    }
    fn gems(n: u32) -> impl Iterator<Item = (u32, u32)> {
        coins(n).into_iter().map(|n| (GEMS.get() as u32, n))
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
        let kind = self.seeds.get(&seed).copied();
        let (least, span) = match kind {
            Some(k) if k.farmable && k.rarity == 1 => (5, 6),
            Some(k) if k.farmable => (4, 6),
            _ => (1, plant.fruit.clamp(1, 4).into()),
        };
        let fruit = least + self.rng.below(span) as u32 + u32::from(self.roll(2));
        let mut gains = vec![(seed - 1, fruit)];
        if self.roll(21) {
            gains.push((seed, 1));
        }
        let gems = self.rng.below(most_gems(kind.map_or(0, |k| k.rarity)) + 1) as u32;
        gains.extend(Self::gems(gems));
        gains
    }

    /// How much fruit clients draw on a new tree.
    pub fn drawn(&mut self, seed: u32) -> u8 {
        let many = self.seeds.get(&seed).is_some_and(|k| k.farmable);
        1 + self.rng.below(if many { 6 } else { 4 }) as u8
    }

    /// `fast` takes a tenth off the time.
    pub fn planted(&mut self, seed: u32, now: u64, fast: bool) -> Extra {
        let ahead = u64::from(self.whole(seed)) * 100 * u64::from(fast);
        Extra {
            // The tree that a seed is mixed with is used up.
            leaves: Some(vec![]),
            spends: Some(seed),
            plant: Some(Plant {
                at: now.saturating_sub(ahead),
                fruit: self.drawn(seed),
                spliced: false,
                splice: None,
            }),
            words: None,
        }
    }

    /// A provider that was just placed or harvested.
    pub fn tended(now: u64) -> Plant {
        Plant {
            at: now,
            fruit: 1,
            spliced: false,
            splice: None,
        }
    }
    /// Everything that a provider has ready.
    pub fn provided(&mut self, raw: u32, plant: Plant, now: u64) -> Vec<(u32, u32)> {
        let Some(provider) = providers::find(raw) else {
            return Vec::new();
        };
        let age = now.saturating_sub(plant.at) / 1000;
        let harvests = age / u64::from(self.whole(raw).max(1));
        let mut gains: BTreeMap<u32, u32> = BTreeMap::new();
        for _ in 0..harvests.min(WAITING.into()) {
            let one = self.rng.below(provider.goods.len() as u64) as usize;
            let (good, most) = provider.goods[one];
            *gains.entry(good.into()).or_default() += 1 + self.rng.below(most.into()) as u32;
        }
        gains.into_iter().collect()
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

    /// Every seed that can actually be grown by mixing two known seeds.
    pub fn recipes(&self) -> impl Iterator<Item = (u32, (u32, u32))> + '_ {
        self.seeds.iter().filter_map(|(&seed, k)| {
            let (a, b) = k.parents?;
            let valid = self.is_seed(a) && self.is_seed(b) && self.spliced(a, b) == Some(seed);
            valid.then_some((seed, (a.min(b), a.max(b))))
        })
    }

    /// Seconds that a tree or a provider takes.
    fn whole(&self, raw: u32) -> u32 {
        if let Some(official) = self.providers.get(&raw) {
            let ours = providers::find(raw).map_or(*official, |p| p.seconds);
            return ours.min(*official);
        }
        self.seeds.get(&raw).map_or(0, |k| k.seconds)
    }
    fn age(&self, seed: u32, plant: Plant, now: u64) -> (u32, u32) {
        let whole = self.whole(seed);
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
        let (age, whole) = self.age(seed, plant, now);
        if let Some(official) = self.providers.get(&seed) {
            // Clients know a longer time, so that a part of it stands for the same part of ours.
            let part = u64::from(age) * u64::from(*official) / u64::from(whole.max(1));
            let mut bytes = vec![9];
            bytes.extend((part as u32).to_le_bytes());
            return (PROVIDES, bytes);
        }
        let age = age.to_le_bytes();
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
            returns: false,
            seedless: false,
            farmable: false,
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
        splice: None,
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
    fn providers_keep_three_harvests_and_clients_see_them_ready_in_time() {
        let mut f = farm().with([(872, 86_400), (928, 43_200), (866, 4)].into());
        const HOUR: u64 = 3_600_000;
        let hen = Farm::tended(1_000);
        let after = |hours: u64| 1_000 + hours * HOUR;
        assert_eq!(f.left(872, hen, after(5)), 3600);
        assert!(f.provided(872, hen, after(5)).is_empty());
        // Half of six hours is drawn as half a day, and all of them as a whole one.
        for (hours, drawn) in [(0, 0u32), (3, 43_200), (6, 86_400), (90, 86_400)] {
            let mut bytes = vec![9];
            bytes.extend(drawn.to_le_bytes());
            assert_eq!(f.sprout(872, hen, after(hours)), (0x0001_0000, bytes));
        }
        // The item file may say less than Kelp.
        assert_eq!(f.left(866, hen, 5_000), 0);
        for _ in 0..200 {
            for (hours, harvests) in [(6, 1), (13, 2), (18, 3), (900, 3)] {
                let eggs = f.provided(872, hen, after(hours));
                assert!(matches!(eggs[..], [(874, n)] if (harvests..=2 * harvests).contains(&n)));
            }
            let mixed = f.provided(928, hen, after(12));
            assert_eq!(mixed.iter().map(|g| g.1).sum::<u32>(), 3);
        }
        assert!(f.provides(872) && !f.provides(3) && !f.is_seed(872));
        assert!(f.provided(2, hen, after(99)).is_empty());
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
        let (mut blocks, mut mined) = ([0u32; 2], [0u32; 2]);
        for _ in 0..N {
            for (n, block) in [(0, 2), (1, 186)] {
                let left = f.broken(block);
                // One kind of thing at most.
                assert!(left.windows(2).all(|w| w[0].0 == w[1].0));
                match left.first() {
                    None => {}
                    Some(one) if *one == (block, 1) => blocks[n] += 1,
                    Some(one) if *one == (block + 1, 1) => seeds[n] += 1,
                    Some((112, _)) => mined[n] += left.iter().map(|l| l.1).sum::<u32>(),
                    other => panic!("{other:?}"),
                }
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
        for (got, percent) in seeds.into_iter().zip([36, 19, 21, 50]) {
            let wanted = N * percent / 100;
            assert!(got.abs_diff(wanted) < N / 50, "{got} instead of {wanted}");
        }
        // Half a gem and 25 gems on average.
        assert!(found[0].abs_diff(N / 2) < N / 50 && found[1].abs_diff(N * 25) < N);
        assert!(blocks[0].abs_diff(N * 4 / 100) < N / 100);
        assert!(blocks[1].abs_diff(N * 8 / 100) < N / 100);
        // Ten of them bring less than their price in the store, also with those that come back.
        for (n, rarity) in [(0, 1), (1, 200)] {
            assert!(
                mined[n] > 0 && mined[n] * 10 < (N - blocks[n]) * u32::from(worth_of_ten(rarity))
            );
        }
        assert_eq!((f.experience(2), f.experience(186)), (1, 40));
        for (returns, seedless) in [(true, false), (false, true)] {
            let kind = f.seeds.get_mut(&3).unwrap();
            (kind.returns, kind.seedless) = (returns, seedless);
            for _ in 0..200 {
                let left = f.broken(2);
                assert!(!returns || left == [(2, 1)]);
                assert!(left.iter().all(|(raw, _)| *raw != 3));
            }
        }
        // Trees of some blocks carry many, however few are drawn on them.
        for (seed, span) in [(3, 5..=11), (17, 4..=10)] {
            f.seeds.get_mut(&seed).unwrap().farmable = true;
            let (mut sum, mut drawn) = (0, [false; 7]);
            for _ in 0..N {
                let fruit = f.harvested(seed, PLANT)[0].1;
                assert!(span.contains(&fruit));
                sum += fruit;
                drawn[usize::from(f.drawn(seed))] = true;
            }
            let wanted = N * (span.start() * 100 + 252) / 100;
            assert!(sum.abs_diff(wanted) < N / 10, "{sum} instead of {wanted}");
            assert_eq!(drawn, [false, true, true, true, true, true, true]);
        }
        let chance = |rarity, farmable| {
            seed_chance(Kind {
                rarity,
                farmable,
                ..f.seeds[&3]
            })
        };
        assert_eq!((chance(1, false), chance(1, true)), (38, 31));
        assert_eq!((chance(30, true), chance(200, true)), (35, 21));
        // Without an item file nothing is a seed.
        assert_eq!(Farm::new(BTreeMap::new()).broken(2), [(2, 1)]);
    }
}
