//! Injected time, cooldowns and rate limits. All state is bounded.
use super::{ComfortError, ComfortResult};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

/// Milliseconds since the Unix epoch. Game code receives time, never reads it.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;
impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    }
}

/// Deterministic clock for tests and simulation.
#[derive(Debug, Default)]
pub struct ManualClock(AtomicU64);
impl ManualClock {
    pub fn new(now_ms: u64) -> Self {
        Self(AtomicU64::new(now_ms))
    }
    pub fn advance(&self, ms: u64) {
        self.0.fetch_add(ms, Ordering::Relaxed);
    }
}
impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// Ticks needed to cover a duration, rounded up.
pub fn ms_to_ticks(ms: u64, tick_hz: u32) -> u64 {
    ms.saturating_mul(u64::from(tick_hz)).div_ceil(1000)
}

/// One deadline per key. Expired entries are reclaimed when full.
#[derive(Clone, Debug)]
pub struct Cooldowns<K> {
    until: BTreeMap<K, u64>,
    capacity: usize,
}

impl<K: Ord + Clone> Cooldowns<K> {
    pub fn new(capacity: usize) -> Self {
        Self {
            until: BTreeMap::new(),
            capacity: capacity.max(1),
        }
    }
    pub fn remaining(&self, key: &K, now: u64) -> u64 {
        self.until.get(key).map_or(0, |t| t.saturating_sub(now))
    }
    /// Starts the cooldown, or reports that the key is still cooling down.
    pub fn start(&mut self, key: K, now: u64, duration: u64) -> ComfortResult<()> {
        let left = self.remaining(&key, now);
        if left > 0 {
            return Err(ComfortError::rate_limited(format!("ready in {left} ms")));
        }
        if self.until.len() >= self.capacity {
            self.until.retain(|_, t| *t > now);
            if self.until.len() >= self.capacity {
                return Err(ComfortError::overloaded("cooldown table full"));
            }
        }
        self.until.insert(key, now.saturating_add(duration));
        Ok(())
    }
    pub fn clear(&mut self, key: &K) {
        self.until.remove(key);
    }
}

/// Integer token bucket per key.
#[derive(Clone, Debug)]
pub struct RateLimiter<K> {
    burst: u32,
    refill_ms: u64,
    // Theoretical arrival time (GCRA). One integer per key instead of a token count.
    arrival: BTreeMap<K, u64>,
    capacity: usize,
}

impl<K: Ord + Clone> RateLimiter<K> {
    /// Allows `burst` actions at once, then one per `refill_ms`.
    pub fn new(burst: u32, refill_ms: u64, capacity: usize) -> ComfortResult<Self> {
        if burst == 0 || refill_ms == 0 || capacity == 0 {
            return Err(ComfortError::config("rate limit values must be positive"));
        }
        Ok(Self {
            burst,
            refill_ms,
            arrival: BTreeMap::new(),
            capacity,
        })
    }
    pub fn allow(&mut self, key: &K, now: u64) -> bool {
        let known = self.arrival.get(key).copied();
        let base = known.unwrap_or(now).max(now);
        if base - now > self.refill_ms.saturating_mul(u64::from(self.burst - 1)) {
            return false;
        }
        if known.is_none() && self.arrival.len() >= self.capacity {
            self.arrival.retain(|_, t| *t > now);
            if self.arrival.len() >= self.capacity {
                return false;
            }
        }
        self.arrival
            .insert(key.clone(), base.saturating_add(self.refill_ms));
        true
    }
    pub fn forget(&mut self, key: &K) {
        self.arrival.remove(key);
    }
}

/// Repeating timer that reports how many periods elapsed.
#[derive(Clone, Copy, Debug)]
pub struct Timer {
    next: u64,
    period: u64,
}

impl Timer {
    pub fn new(now: u64, period: u64) -> ComfortResult<Self> {
        if period == 0 {
            return Err(ComfortError::validation("timer period must be positive"));
        }
        Ok(Self {
            next: now.saturating_add(period),
            period,
        })
    }
    pub fn elapsed(&mut self, now: u64) -> u64 {
        if now < self.next {
            return 0;
        }
        let fires = (now - self.next) / self.period + 1;
        self.next = self.next.saturating_add(fires.saturating_mul(self.period));
        fires
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cooldowns_and_limits_recover_and_stay_bounded() {
        let mut c = Cooldowns::new(2);
        c.start("a", 0, 10).unwrap();
        assert!(c.start("a", 9, 10).is_err());
        c.start("a", 10, 10).unwrap();
        c.start("b", 10, 10).unwrap();
        assert!(c.start("c", 11, 10).is_err());
        c.start("c", 20, 10).unwrap();

        let mut r = RateLimiter::new(3, 100, 2).unwrap();
        assert_eq!((0..10).filter(|_| r.allow(&1, 1000)).count(), 3);
        assert!(!r.allow(&1, 1099) && r.allow(&1, 1100) && !r.allow(&1, 1100));
        assert!(r.allow(&2, 1100) && !r.allow(&3, 1100));
        assert_eq!((0..10).filter(|_| r.allow(&3, 9000)).count(), 3);
    }

    #[test]
    fn timers_catch_up_without_drift() {
        let mut t = Timer::new(0, 10).unwrap();
        assert_eq!(
            (t.elapsed(9), t.elapsed(35), t.elapsed(39), t.elapsed(40)),
            (0, 3, 0, 1)
        );
        assert_eq!(ms_to_ticks(101, 20), 3);
    }
}
