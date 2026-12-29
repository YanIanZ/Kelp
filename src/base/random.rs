//! Reproducible randomness. Output is part of the world format: changing an
//! algorithm here requires a new generator version.
use super::{num::fnv1a, ComfortError, ComfortResult};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Seed(pub u64);

impl Seed {
    pub fn from_name(name: &str) -> Self {
        Self(mix(fnv1a(name.as_bytes())))
    }
    /// Independent stream for a subsystem, unaffected by draws elsewhere.
    pub fn derive(self, label: &str) -> Self {
        Self(mix(self.0 ^ fnv1a(label.as_bytes())))
    }
    pub fn rng(self) -> GameRng {
        GameRng(self.0)
    }
    /// Stateless value for a lattice point.
    pub fn at(self, x: i32, y: i32) -> u64 {
        mix(mix(self.0 ^ u64::from(x as u32)) ^ (u64::from(y as u32) << 32))
    }
}

fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// SplitMix64. For gameplay only, never for tokens or secrets.
#[derive(Clone, Debug)]
pub struct GameRng(u64);

impl GameRng {
    pub fn next_u64(&mut self) -> u64 {
        let out = mix(self.0);
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        out
    }
    /// Unbiased value below `bound`. A zero bound yields zero.
    pub fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return 0;
        }
        let reject = bound.wrapping_neg() % bound;
        loop {
            let wide = u128::from(self.next_u64()) * u128::from(bound);
            if wide as u64 >= reject {
                return (wide >> 64) as u64;
            }
        }
    }
    /// Inclusive range. A reversed range yields its start.
    pub fn range(&mut self, range: RangeInclusive<i32>) -> i32 {
        let (a, b) = (i64::from(*range.start()), i64::from(*range.end()));
        if b <= a {
            return a as i32;
        }
        (a + self.below((b - a + 1) as u64) as i64) as i32
    }
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u32 << 24) as f32
    }
    pub fn chance(&mut self, p: Probability) -> bool {
        self.below(u64::from(Probability::ONE.0)) < u64::from(p.0)
    }
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        items.get(self.below(items.len() as u64) as usize)
    }
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i as u64 + 1) as usize);
        }
    }
}

/// Exact probability in parts per million.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct Probability(u32);

impl Probability {
    pub const NEVER: Self = Self(0);
    pub const ONE: Self = Self(1_000_000);
    pub fn from_ppm(ppm: u32) -> ComfortResult<Self> {
        if ppm > Self::ONE.0 {
            return Err(ComfortError::validation("probability above 100%"));
        }
        Ok(Self(ppm))
    }
    /// Values above 100 saturate.
    pub const fn percent(percent: u32) -> Self {
        Self(if percent >= 100 { 100 } else { percent } * 10_000)
    }
    pub const fn ppm(self) -> u32 {
        self.0
    }
}
impl TryFrom<u32> for Probability {
    type Error = ComfortError;
    fn try_from(ppm: u32) -> ComfortResult<Self> {
        Self::from_ppm(ppm)
    }
}
impl From<Probability> for u32 {
    fn from(p: Probability) -> u32 {
        p.0
    }
}

/// Weighted selection in O(log n).
#[derive(Clone, Debug)]
pub struct WeightedTable<T> {
    entries: Vec<(u64, T)>,
}

impl<T> WeightedTable<T> {
    /// Zero weights are dropped. A table without any weight is an error.
    pub fn new(entries: impl IntoIterator<Item = (u32, T)>) -> ComfortResult<Self> {
        let mut total = 0u64;
        let entries: Vec<_> = entries
            .into_iter()
            .filter(|(weight, _)| *weight > 0)
            .map(|(weight, value)| {
                total += u64::from(weight);
                (total, value)
            })
            .collect();
        if entries.is_empty() {
            return Err(ComfortError::validation("weighted table is empty"));
        }
        Ok(Self { entries })
    }
    pub fn total(&self) -> u64 {
        self.entries.last().map_or(0, |e| e.0)
    }
    pub fn pick(&self, rng: &mut GameRng) -> &T {
        let roll = rng.below(self.total());
        &self.entries[self.entries.partition_point(|e| e.0 <= roll)].1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_is_frozen() {
        // Published SplitMix64 vector for seed 1234567.
        let mut rng = Seed(1234567).rng();
        assert_eq!(rng.next_u64(), 6457827717110365317);
        assert_eq!(rng.next_u64(), 3203168211198807973);
        assert_ne!(Seed(1).derive("caves"), Seed(1).derive("ores"));
        assert_ne!(Seed(1).at(2, 3), Seed(1).at(3, 2));
    }

    #[test]
    fn selection_follows_weights_and_bounds() {
        let table = WeightedTable::new([(0, 'x'), (1, 'a'), (3, 'b')]).unwrap();
        let mut rng = Seed(9).rng();
        let hits = (0..40_000).filter(|_| *table.pick(&mut rng) == 'b').count();
        assert!((29_400..30_600).contains(&hits), "{hits}");
        assert!(WeightedTable::<u8>::new([(0, 1)]).is_err());
        for _ in 0..1000 {
            assert!((-3..=3).contains(&rng.range(-3..=3)));
            assert!((0.0..1.0).contains(&rng.unit()));
        }
        assert_eq!(rng.range(i32::MIN..=i32::MIN), i32::MIN);
        assert!(!rng.chance(Probability::NEVER) && rng.chance(Probability::ONE));
        assert!(Probability::from_ppm(1_000_001).is_err());
    }
}
