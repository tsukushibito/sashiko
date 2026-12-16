//! High-level capacity decisions. Only a configuration change may grow storage.
//! The owner retains its old state on failure. A tick never waits for a slot.
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Importance {
    /// Hold the affected update (including its input) until it can commit.
    Required,
    /// Resume later without holding back the simulation.
    Deferrable,
    /// A missed opportunity expires immediately.
    Optional,
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Accepted,
    Blocked,
    Deferred,
    Skipped,
}

impl Importance {
    pub(crate) fn unavailable(self) -> Outcome {
        match self {
            Self::Required => Outcome::Blocked,
            Self::Deferrable => Outcome::Deferred,
            Self::Optional => Outcome::Skipped,
        }
    }
}

/// One reusable slot for unaccepted work. Accepted resources belong to the
/// submitting subsystem until completion, independently of this slot.
pub struct Pending<T> {
    work: Option<T>,
    importance: Importance,
    stats: RetryStats,
}

/// Saturating counts for a single slot across changes. Pressure counts attempts,
/// cancellations count discarded outstanding requests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetryStats {
    pub pressure: u64,
    pub cancelled: u64,
}

impl<T> Pending<T> {
    pub fn new(importance: Importance) -> Self {
        Self {
            work: None,
            importance,
            stats: RetryStats::default(),
        }
    }

    pub fn stats(&self) -> RetryStats {
        self.stats
    }

    /// Supersede a stale request, returning its resources before the new attempt.
    pub fn replace(&mut self, work: T) {
        self.cancel();
        self.work = Some(work);
    }

    /// Keep one request for the same update. The caller decides which input
    /// edges or deltas survive when a newer sample arrives before acceptance.
    pub fn coalesce(&mut self, mut latest: T, merge: impl FnOnce(&mut T, T)) {
        if let Some(previous) = self.work.take() {
            merge(&mut latest, previous);
        }
        self.work = Some(latest);
    }

    pub fn cancel(&mut self) {
        if self.work.take().is_some() {
            self.stats.cancelled = self.stats.cancelled.saturating_add(1);
        }
    }

    /// Attempt at most once per call. Return false only for transient pressure,
    /// retaining the updated cursor and remaining allowance. Accepted, skipped
    /// and failed operations are terminal. None means there is no work left.
    pub fn poll<E>(
        &mut self,
        attempt: impl FnOnce(&mut T) -> Result<bool, E>,
    ) -> Result<Option<Outcome>, E> {
        let Some(mut work) = self.work.take() else {
            return Ok(None);
        };
        let outcome = if attempt(&mut work)? {
            Outcome::Accepted
        } else {
            self.stats.pressure = self.stats.pressure.saturating_add(1);
            let outcome = self.importance.unavailable();
            if outcome != Outcome::Skipped {
                self.work = Some(work);
            }
            outcome
        };
        Ok(Some(outcome))
    }
}

/// Capacity in one caller-specified unit (bytes, slots, bodies, ...).
/// The peak bound includes both generations when a rebuild replaces storage.
#[derive(Clone, Copy, Debug)]
pub struct Capacity {
    pub initial: usize,
    pub limit: usize,
    pub peak_limit: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeError<E> {
    Limit {
        required: usize,
        limit: usize,
    },
    Peak {
        current: usize,
        replacement: usize,
        limit: usize,
    },
    Prepare(E),
}

impl<E: std::fmt::Display> std::fmt::Display for ChangeError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Limit { required, limit } => write!(f, "requires {required}, limit {limit}"),
            Self::Peak {
                current,
                replacement,
                limit,
            } => write!(
                f,
                "live {current} + replacement {replacement} exceeds peak {limit}"
            ),
            Self::Prepare(e) => e.fmt(f),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for ChangeError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Prepare(e) => Some(e),
            _ => None,
        }
    }
}

impl Capacity {
    /// Prepare one replacement at an explicit change boundary. The closure must
    /// publish atomically on success and leave the previous owner intact on error.
    /// Pass zero as current for initial preparation. Never shrink on a smaller request.
    pub fn prepare<E>(
        self,
        current: usize,
        required: usize,
        replace: impl FnOnce(usize) -> Result<(), E>,
    ) -> Result<usize, ChangeError<E>> {
        let next = current.max(self.initial).max(required);
        if next > self.limit {
            return Err(ChangeError::Limit {
                required: next,
                limit: self.limit,
            });
        }
        let replacement = if next == current { 0 } else { next };
        if current
            .checked_add(replacement)
            .is_none_or(|peak| peak > self.peak_limit)
        {
            return Err(ChangeError::Peak {
                current,
                replacement,
                limit: self.peak_limit,
            });
        }
        if next != current {
            replace(next).map_err(ChangeError::Prepare)?;
        }
        Ok(next)
    }
}

/// One monitor per kind of change. A zero-sized no-op without capacity diagnostics.
/// Use on the control thread only, outside the mixer and the steady draw path.
#[derive(Default)]
pub struct ChangeMonitor {
    #[cfg(feature = "capacity-diagnostics")]
    growth: Warnings,
    #[cfg(feature = "capacity-diagnostics")]
    slow: Warnings,
}

#[cfg(feature = "capacity-diagnostics")]
#[derive(Default)]
struct Warnings {
    count: u64,
    maximum: u128,
}

#[cfg(feature = "capacity-diagnostics")]
impl Warnings {
    fn record(&mut self, value: u128) -> bool {
        self.count = self.count.saturating_add(1);
        self.maximum = self.maximum.max(value);
        self.count.is_power_of_two()
    }
}

impl ChangeMonitor {
    /// Report a completed live change. Pass None for operations with no resize.
    /// Measure elapsed time before calling so logging cannot inflate the sample.
    #[inline]
    pub fn observe(
        &mut self,
        name: &'static str,
        growth: Option<(usize, usize, usize)>,
        elapsed: Duration,
        target: Duration,
    ) {
        #[cfg(not(feature = "capacity-diagnostics"))]
        let _ = (name, growth, elapsed, target);
        #[cfg(feature = "capacity-diagnostics")]
        {
            use std::io::Write;
            // A closed diagnostics stream must not change a successful commit.
            if let Some((old, required, new)) = growth
                && new > old
                && self.growth.record(required as u128)
            {
                let _ = writeln!(
                    std::io::stderr(),
                    "[capacity] {name}: reserved={old} required={required} new={new} count={} max_required={}",
                    self.growth.count,
                    self.growth.maximum
                );
            }
            if elapsed > target && self.slow.record(elapsed.as_micros()) {
                let _ = writeln!(
                    std::io::stderr(),
                    "[capacity] {name}: target_us={} elapsed_us={} count={} max_us={}",
                    target.as_micros(),
                    elapsed.as_micros(),
                    self.slow.count,
                    self.slow.maximum
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
