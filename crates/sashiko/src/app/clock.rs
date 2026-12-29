use std::{num::NonZeroU32, time::Duration};

// Elapsed nanoseconds times updates per second, in billionths of a tick.
const TICK: u128 = 1_000_000_000;

/// A display clock for [super::App]. Advance once per new image, including
/// time spent retrying the preceding image. Exclude pauses in the host.
/// The two latest simulation states bracket the requested display time.
pub struct FrameClock {
    rate: NonZeroU32,
    max_ticks: NonZeroU32,
    refresh: Option<u32>,
    period_remainder: u128,
    elapsed: u128,
    sample: u128,
}

impl FrameClock {
    pub(super) fn new(rate: NonZeroU32, max_ticks: NonZeroU32) -> Self {
        Self {
            rate,
            max_ticks,
            refresh: None,
            period_remainder: 0,
            elapsed: 0,
            sample: 0,
        }
    }

    /// Follow the display when its rate is within 1/120 of the update rate.
    /// Unknown, zero and other rates sample elapsed time directly. A change
    /// preserves the current pose and any outstanding catch-up work.
    pub fn set_refresh(&mut self, millihertz: Option<u32>) {
        let target = u64::from(self.rate.get()) * 1000;
        let matched = millihertz.filter(|&r| target.abs_diff(u64::from(r)) * 120 <= target);
        if matched != self.refresh {
            self.refresh = matched;
            self.period_remainder = 0;
        }
    }

    /// Suggested per-attempt presentation wait, one matched refresh rounded
    /// up to a millisecond. Pass this to the presenter's set_frame_pacing.
    pub fn presentation_budget(&self) -> Option<Duration> {
        self.refresh
            .map(|r| Duration::from_millis(1_000_000_u64.div_ceil(u64::from(r))))
    }

    /// Return the number of updates needed through the next sample, rounded
    /// up so interpolation never extrapolates. Each nonzero interval pays
    /// off at most the configured number of ticks, retaining any excess.
    pub fn advance(&mut self, interval: Duration) -> u128 {
        if interval.is_zero() {
            return 0;
        }
        let rate = u128::from(self.rate.get());
        self.elapsed = self.elapsed.saturating_add(interval.as_nanos() * rate);
        let old = self.sample;
        // Smooth early/late FIFO returns by predicting one display interval.
        // Allow one tick of lag, or a queued image plus 1/4 tick of jitter
        // ahead. After a stall, catch up directly against elapsed time.
        let target = match self.refresh {
            Some(refresh) if self.elapsed <= old + 3 * TICK => {
                let divisor = u128::from(refresh);
                let numerator = TICK * rate * 1000 + self.period_remainder;
                self.period_remainder = numerator % divisor;
                (old + numerator / divisor).clamp(
                    self.elapsed.saturating_sub(TICK),
                    self.elapsed + 5 * TICK / 4,
                )
            }
            _ => self.elapsed,
        };
        self.sample = target.clamp(old, old + u128::from(self.max_ticks.get()) * TICK);
        let ticks = self.sample.div_ceil(TICK) - old.div_ceil(TICK);
        // Retain only the common fractional phase and relative time debt.
        let base = self.elapsed.min(self.sample) / TICK * TICK;
        self.elapsed -= base;
        self.sample -= base;
        ticks
    }

    /// Weight of the previous state in a linear blend with the latest state.
    /// An exact tick shows the latest state alone (weight zero).
    pub fn previous_weight(&self) -> f64 {
        (self.sample.next_multiple_of(TICK) - self.sample) as f64 / TICK as f64
    }
}

#[cfg(test)]
mod tests;
