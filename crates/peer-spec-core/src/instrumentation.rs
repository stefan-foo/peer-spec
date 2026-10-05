//! Lock-hold and queue-wait measurement (REQ-072.4, design §9).
//!
//! Each [`Histogram`] counts durations into fixed buckets with relaxed atomics. Histograms are
//! owned by the structure they measure (the writer of one workbench, each lane of one executor),
//! so concurrent tests that use separate workbenches or executors never see each other's samples.
//!
//! Recording is always on, in every build. A sample costs two monotonic clock reads and a few
//! relaxed atomic additions, which is negligible next to the SQLite transaction or thread hand-off
//! it measures. Keeping it in release builds lets the REQ-050.9 budgets be measured in the real
//! application (T2.10) without a separate build, and avoids a feature flag that integration tests
//! would have to enable. This module depends on nothing else in the crate.
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Upper bounds of the buckets, in microseconds. A sample above the last bound counts in a final
/// overflow bucket. The bounds bracket the REQ-050.9 budgets (50 ms and 250 ms writer hold,
/// 100 ms interactive queue wait, 2 s admission).
const BUCKET_BOUNDS_MICROS: [u64; 15] = [
    100, 250, 500, 1_000, 2_500, 5_000, 10_000, 25_000, 50_000, 100_000, 250_000, 500_000,
    1_000_000, 2_000_000, 5_000_000,
];
const BUCKETS: usize = BUCKET_BOUNDS_MICROS.len() + 1;

/// A fixed-bucket duration histogram that can be recorded from any thread without a lock.
///
/// Invariant: `count` equals the sum of the bucket counts once concurrent recordings finished.
/// A snapshot taken during a recording may differ by that one sample.
pub(crate) struct Histogram {
    buckets: [AtomicU64; BUCKETS],
    count: AtomicU64,
    total_micros: AtomicU64,
    max_micros: AtomicU64,
}

/// A copy of a [`Histogram`] at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistogramSnapshot {
    /// Upper bound of each bucket except the last, which counts every longer sample.
    pub bucket_upper_bounds: Vec<Duration>,
    /// One count per bucket; its length is `bucket_upper_bounds.len() + 1`.
    pub bucket_counts: Vec<u64>,
    pub count: u64,
    pub total: Duration,
    pub max: Duration,
}

impl Histogram {
    pub(crate) fn new() -> Self {
        Self {
            buckets: std::array::from_fn(|_| AtomicU64::new(0)),
            count: AtomicU64::new(0),
            total_micros: AtomicU64::new(0),
            max_micros: AtomicU64::new(0),
        }
    }

    pub(crate) fn record(&self, duration: Duration) {
        let micros = u64::try_from(duration.as_micros()).unwrap_or(u64::MAX);
        let bucket = BUCKET_BOUNDS_MICROS
            .iter()
            .position(|bound| micros <= *bound)
            .unwrap_or(BUCKET_BOUNDS_MICROS.len());
        self.buckets[bucket].fetch_add(1, Ordering::Relaxed);
        self.count.fetch_add(1, Ordering::Relaxed);
        self.total_micros.fetch_add(micros, Ordering::Relaxed);
        self.max_micros.fetch_max(micros, Ordering::Relaxed);
    }

    pub(crate) fn snapshot(&self) -> HistogramSnapshot {
        HistogramSnapshot {
            bucket_upper_bounds: BUCKET_BOUNDS_MICROS
                .iter()
                .map(|micros| Duration::from_micros(*micros))
                .collect(),
            bucket_counts: self
                .buckets
                .iter()
                .map(|bucket| bucket.load(Ordering::Relaxed))
                .collect(),
            count: self.count.load(Ordering::Relaxed),
            total: Duration::from_micros(self.total_micros.load(Ordering::Relaxed)),
            max: Duration::from_micros(self.max_micros.load(Ordering::Relaxed)),
        }
    }

    /// Clears every count, for a measurement that starts at a known point.
    pub(crate) fn reset(&self) {
        for bucket in &self.buckets {
            bucket.store(0, Ordering::Relaxed);
        }
        self.count.store(0, Ordering::Relaxed);
        self.total_micros.store(0, Ordering::Relaxed);
        self.max_micros.store(0, Ordering::Relaxed);
    }
}

impl HistogramSnapshot {
    /// The upper bound of the bucket that contains quantile `q` (0.0–1.0), or `None` when there
    /// are no samples. A quantile in the overflow bucket reports the observed maximum.
    pub fn quantile_upper_bound(&self, q: f64) -> Option<Duration> {
        if self.count == 0 {
            return None;
        }
        let rank = ((q.clamp(0.0, 1.0) * self.count as f64).ceil() as u64).max(1);
        let mut seen = 0;
        for (index, count) in self.bucket_counts.iter().enumerate() {
            seen += count;
            if seen >= rank {
                return Some(
                    self.bucket_upper_bounds
                        .get(index)
                        .copied()
                        .unwrap_or(self.max),
                );
            }
        }
        Some(self.max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_fall_into_their_buckets_and_reset_clears_them() {
        let histogram = Histogram::new();
        histogram.record(Duration::from_micros(80));
        histogram.record(Duration::from_millis(30));
        histogram.record(Duration::from_secs(10));
        let snapshot = histogram.snapshot();
        assert_eq!(snapshot.count, 3);
        assert_eq!(snapshot.bucket_counts[0], 1);
        assert_eq!(
            snapshot.bucket_counts[8], 1,
            "30 ms is within the 50 ms bucket"
        );
        assert_eq!(snapshot.bucket_counts[BUCKETS - 1], 1);
        assert_eq!(snapshot.max, Duration::from_secs(10));
        assert_eq!(
            snapshot.quantile_upper_bound(0.5),
            Some(Duration::from_millis(50))
        );
        assert_eq!(
            snapshot.quantile_upper_bound(1.0),
            Some(Duration::from_secs(10))
        );
        histogram.reset();
        assert_eq!(histogram.snapshot().count, 0);
        assert_eq!(histogram.snapshot().quantile_upper_bound(0.99), None);
    }
}
