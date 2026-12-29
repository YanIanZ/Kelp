//! Counts how long things take, in memory of fixed size. With `KELP_METRICS=1` a line of
//! JSON goes to stderr every minute, and always one at the end. It names no player.
use std::fmt::Write;
use std::time::Duration;

/// Four steps for every doubling, from a microsecond to more than a minute.
const BUCKETS: usize = 108;

#[derive(Clone)]
pub(super) struct Histogram {
    buckets: [u64; BUCKETS],
    count: u64,
    max: Duration,
}
impl Default for Histogram {
    fn default() -> Self {
        Self {
            buckets: [0; BUCKETS],
            count: 0,
            max: Duration::ZERO,
        }
    }
}

fn bucket(us: u64) -> usize {
    if us < 4 {
        return us as usize;
    }
    let octave = us.ilog2() as usize;
    let quarter = (us >> (octave - 2)) as usize & 3;
    (octave * 4 + quarter - 4).min(BUCKETS - 1)
}
/// The largest value of a bucket, so that nothing is reported as faster than it was.
fn upper(bucket: usize) -> u64 {
    if bucket < 4 {
        return bucket as u64;
    }
    let (octave, quarter) = ((bucket + 4) / 4, (bucket + 4) % 4);
    ((4 + quarter as u64 + 1) << (octave - 2)) - 1
}

impl Histogram {
    pub fn note(&mut self, took: Duration) {
        let us = u64::try_from(took.as_micros()).unwrap_or(u64::MAX);
        self.buckets[bucket(us)] += 1;
        self.count += 1;
        self.max = self.max.max(took);
    }
    /// At most a quarter too high, never above the maximum.
    fn percentile(&self, p: u64) -> u64 {
        let wanted = (self.count * p).div_ceil(100).max(1);
        let max = self.max.as_micros() as u64;
        let mut seen = 0;
        for (i, n) in self.buckets.iter().enumerate() {
            seen += n;
            if seen >= wanted {
                return upper(i).min(max);
            }
        }
        max
    }
    fn write(&self, name: &str, out: &mut String) {
        let [p50, p95, p99] = [50, 95, 99].map(|p| self.percentile(p));
        let (n, max) = (self.count, self.max.as_micros());
        let _ = write!(
            out,
            ",\"{name}_us\":{{\"n\":{n},\"p50\":{p50},\"p95\":{p95},\"p99\":{p99},\"max\":{max}}}"
        );
    }
}

/// What the ledger measures, partly on the threads that write.
#[derive(Clone, Default)]
pub(super) struct Storage {
    /// From the first change of a batch until it is handed to the store.
    pub waited: Histogram,
    /// Writing one batch durably.
    pub commit: Histogram,
    pub compaction: Histogram,
    /// Most changes in one batch.
    pub deepest: usize,
}

#[derive(Default)]
pub(super) struct Gauges {
    /// One simulation step, with everything that is done only then.
    pub step: Histogram,
    /// One event of the network helper, with a step if it was due.
    pub event: Histogram,
    /// Most changes, commands and entries that waited for something at the same time.
    pub pending: usize,
}
impl Gauges {
    /// `network` says what kind of addresses were counted and how many connections were
    /// refused. Addresses inside a tunnel say nothing about where players are.
    pub fn report(
        &self,
        seconds: u64,
        players: usize,
        network: (&str, u64),
        storage: &Storage,
    ) -> String {
        let (kind, refused) = network;
        let mut out = format!(
            "{{\"seconds\":{seconds},\"players\":{players},\"network\":\"{kind}\",\"refused\":{refused}"
        );
        self.step.write("step", &mut out);
        self.event.write("event", &mut out);
        storage.waited.write("batch_wait", &mut out);
        storage.commit.write("commit", &mut out);
        storage.compaction.write("compaction", &mut out);
        let _ = write!(
            out,
            ",\"batch_max\":{},\"pending_max\":{}",
            storage.deepest, self.pending
        );
        if let Some((now, peak)) = memory() {
            let _ = write!(out, ",\"rss_kib\":{now},\"rss_peak_kib\":{peak}");
        }
        out.push('}');
        out
    }
}

/// Resident memory now and at most, in KiB. Only Linux tells without a library.
fn memory() -> Option<(u64, u64)> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let field = |name| {
        let line = status.lines().find_map(|line| line.strip_prefix(name))?;
        line.trim().strip_suffix(" kB")?.parse().ok()
    };
    Some((field("VmRSS:")?, field("VmHWM:")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_are_close_and_never_too_low() {
        for us in (0..5_000).chain([65_535, 1_000_000, 60_000_000]) {
            let top = upper(bucket(us));
            assert!(top >= us && top <= us + us / 4, "{us} becomes {top}");
        }
        assert_eq!(bucket(u64::MAX), BUCKETS - 1);
        let mut h = Histogram::default();
        assert_eq!(h.percentile(99), 0);
        for us in 1..=1_000 {
            h.note(Duration::from_micros(us));
        }
        let [p50, p99, all] = [50, 99, 100].map(|p| h.percentile(p));
        assert!((500..=625).contains(&p50) && (990..=1_000).contains(&p99));
        assert_eq!((all, h.count), (1_000, 1_000));
    }

    #[test]
    fn the_report_is_json() {
        let mut gauges = Gauges::default();
        gauges.step.note(Duration::from_millis(3));
        let text = gauges.report(60, 2, ("tunnel", 1), &Storage::default());
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["step_us"]["max"], 3_000);
        assert_eq!(
            (&json["players"], &json["commit_us"]["n"]),
            (&2.into(), &0.into())
        );
    }
}
