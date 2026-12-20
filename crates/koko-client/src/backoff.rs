//! Reconnect backoff: exponential with full jitter, reset on success.

use std::time::Duration;

/// Computes reconnect delays: 500ms doubling to a 15s cap (matching the reference client), full jitter.
#[derive(Debug, Clone)]
pub struct Backoff {
    attempt: u32,
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new()
    }
}

impl Backoff {
    /// A fresh backoff (next delay is the base delay).
    pub fn new() -> Self {
        Self { attempt: 0 }
    }

    /// Records a successful connection; the next failure starts over.
    pub fn reset(&mut self) {
        self.attempt = 0;
    }

    /// The ceiling for the next delay before jitter.
    pub fn ceiling(&self) -> Duration {
        let exp = 500u64.saturating_mul(1u64 << self.attempt.min(8));
        Duration::from_millis(exp.min(15_000))
    }

    /// The next delay: uniform in `[0, ceiling]`. `rand_unit` is a caller-
    /// supplied value in `[0, 1)` so tests stay deterministic.
    pub fn next_delay(&mut self, rand_unit: f64) -> Duration {
        let ceiling = self.ceiling();
        self.attempt = self.attempt.saturating_add(1);
        // NaN would panic in `mul_f64`; treat a broken jitter
        // source as full ceiling rather than hammering reconnect.
        let unit = if rand_unit.is_nan() {
            1.0
        } else {
            rand_unit.clamp(0.0, 1.0)
        };
        ceiling.mul_f64(unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ceiling_doubles_to_cap() {
        let mut b = Backoff::new();
        assert_eq!(b.ceiling(), Duration::from_millis(500));
        b.next_delay(1.0);
        assert_eq!(b.ceiling(), Duration::from_secs(1));
        for _ in 0..20 {
            b.next_delay(1.0);
        }
        assert_eq!(b.ceiling(), Duration::from_secs(15));
    }

    #[test]
    fn jitter_scales_and_clamps_out_of_range_units() {
        let mut b = Backoff::new();
        assert_eq!(b.next_delay(0.0), Duration::ZERO);
        // Attempt advanced even for a zero delay: ceiling doubled.
        assert_eq!(b.ceiling(), Duration::from_secs(1));
        assert_eq!(b.next_delay(0.25), Duration::from_millis(250));
        assert_eq!(b.next_delay(-3.0), Duration::ZERO);
        assert_eq!(b.next_delay(7.5), Duration::from_secs(4));
        assert_eq!(b.next_delay(f64::INFINITY), Duration::from_secs(8));
        assert_eq!(b.next_delay(f64::NEG_INFINITY), Duration::ZERO);
    }

    #[test]
    fn nan_jitter_falls_back_to_ceiling_not_panic() {
        let mut b = Backoff::new();
        assert_eq!(b.next_delay(f64::NAN), Duration::from_millis(500));
        assert_eq!(b.ceiling(), Duration::from_secs(1));
    }

    #[test]
    fn ceiling_hits_cap_exactly_at_fifth_failure() {
        let mut b = Backoff::new();
        let ceilings: Vec<_> = (0..7)
            .map(|_| {
                let ceiling = b.ceiling();
                b.next_delay(0.0);
                ceiling
            })
            .collect();
        assert_eq!(
            ceilings,
            [500, 1_000, 2_000, 4_000, 8_000, 15_000, 15_000].map(Duration::from_millis)
        );
    }

    #[test]
    fn reset_restarts_the_sequence() {
        let mut b = Backoff::new();
        b.next_delay(0.5);
        b.reset();
        assert_eq!(b.ceiling(), Duration::from_millis(500));
    }

    #[test]
    fn capped_backoff_stays_capped_and_clones_are_independent() {
        let mut b = Backoff::new();
        for _ in 0..100 {
            assert!(b.next_delay(1.0) <= Duration::from_secs(15));
        }
        assert_eq!(b.ceiling(), Duration::from_secs(15));
        // A clone carries the attempt count but then diverges:
        // resetting one must not reset the other.
        let mut cloned = b.clone();
        cloned.reset();
        assert_eq!(cloned.ceiling(), Duration::from_millis(500));
        assert_eq!(b.ceiling(), Duration::from_secs(15));
        // Default is a fresh sequence, like `new`.
        assert_eq!(Backoff::default().ceiling(), Duration::from_millis(500));
    }
}
