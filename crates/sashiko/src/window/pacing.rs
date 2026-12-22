//! Gate new updates. A late frame never accumulates catch-up credit.
use std::{
    num::NonZeroU16,
    time::{Duration, Instant},
};

pub(super) struct Pacer {
    interval: Duration,
    next: Option<Instant>,
    waiting: bool,
}

/// A single capped update. The nominal start excludes ordinary timer
/// jitter, but follows a reset or a missed deadline.
#[derive(Clone, Copy, Debug)]
pub struct FrameSchedule {
    start: Instant,
    period: Duration,
}

impl FrameSchedule {
    fn remaining(self, offset: Duration, now: Instant) -> Duration {
        (self.start + offset.min(self.period / 2)).saturating_duration_since(now)
    }

    /// Optional application pacing point for WindowRenderer::draw_with_pacing.
    /// Wait until an offset from the scheduled update start, capped at half
    /// a period. Late submissions proceed immediately. Only the last
    /// 700 microseconds may use cooperative yielding instead of a timer.
    pub fn wait_before_present(self, offset: Duration) {
        let now = Instant::now();
        let left = self.remaining(offset, now);
        if !left.is_zero() {
            #[cfg(feature = "frame-profiling")]
            let _wait = super::trace::zone("present_delay");
            let target = now + left;
            if let Some(sleep) = left.checked_sub(Duration::from_micros(700)) {
                std::thread::sleep(sleep);
            }
            while Instant::now() < target {
                std::thread::yield_now();
            }
        }
    }
}

impl Pacer {
    pub(super) fn new(fps: NonZeroU16) -> Self {
        Self {
            interval: Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(fps.get()))),
            next: None,
            waiting: false,
        }
    }

    pub(super) fn reset(&mut self) {
        self.next = None;
        self.waiting = false;
    }

    pub(super) fn schedule(&self) -> Option<FrameSchedule> {
        self.next.map(|next| FrameSchedule {
            start: next - self.interval,
            period: self.interval,
        })
    }

    /// A message can wake the event loop before the deadline. Keep waiting
    /// without changing the clock in that case.
    pub(super) fn defer(&mut self, now: Instant) -> Option<Instant> {
        let mut base = now;
        if let Some(next) = self.next {
            if now < next {
                self.waiting = true;
                return Some(next);
            }
            // Keep the phase across ordinary timer jitter. Rebase after a
            // work overrun or a missed wake that would leave less than half
            // a period before the next update.
            if self.waiting && now.duration_since(next) <= self.interval / 2 {
                base = next;
            }
        }
        self.waiting = false;
        self.next = Some(base + self.interval);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_submit_wait_only_uses_the_unused_part_of_the_budget() {
        let mut p = Pacer::new(NonZeroU16::new(50).unwrap());
        let t = Instant::now();
        let ms = Duration::from_millis;
        assert!(p.schedule().is_none());
        p.defer(t);
        p.defer(t + ms(8));
        p.defer(t + ms(22));
        let f = p.schedule().unwrap();
        assert_eq!(f.remaining(ms(8), t + ms(25)), ms(3));
        assert_eq!(f.remaining(ms(8), t + ms(29)), Duration::ZERO);
        assert_eq!(f.remaining(Duration::MAX, t + ms(25)), ms(5));
        p.defer(t + ms(50));
        assert_eq!(p.schedule().unwrap().remaining(ms(8), t + ms(55)), ms(3));
        p.reset();
        assert!(p.schedule().is_none());
    }

    #[test]
    fn early_wakeups_do_not_advance_the_deadline() {
        let mut p = Pacer::new(NonZeroU16::new(60).unwrap());
        let start = Instant::now();
        let deadline = start + Duration::from_nanos(16_666_667);
        assert_eq!(p.defer(start), None);
        assert_eq!(p.defer(start), Some(deadline));
        assert_eq!(p.defer(deadline - Duration::from_nanos(1)), Some(deadline));
        assert_eq!(p.defer(deadline), None);
    }

    #[test]
    fn timer_jitter_does_not_accumulate_or_shorten_a_frame_after_a_stall() {
        let mut p = Pacer::new(NonZeroU16::new(100).unwrap());
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(p.defer(start), None);
        for i in 1..100 {
            assert_eq!(p.defer(at(i * 10 - 2)), Some(at(i * 10)));
            assert_eq!(p.defer(at(i * 10 + 1)), None);
        }
        assert_eq!(p.defer(at(995)), Some(at(1000)));
        assert_eq!(p.defer(at(1009)), None);
        assert_eq!(p.defer(at(1010)), Some(at(1019)));
        assert_eq!(p.defer(at(1019)), None);
        // Work itself takes 12 ms without an event wait.
        assert_eq!(p.defer(at(1031)), None);
        assert_eq!(p.defer(at(1032)), Some(at(1041)));
    }

    #[test]
    fn late_frames_and_resume_never_trigger_a_burst() {
        let mut p = Pacer::new(NonZeroU16::new(100).unwrap());
        let start = Instant::now();
        assert_eq!(p.defer(start), None);
        let late = start + Duration::from_secs(2);
        assert_eq!(p.defer(late), None);
        assert_eq!(p.defer(late), Some(late + Duration::from_millis(10)));
        p.reset();
        assert_eq!(p.defer(late), None);
    }
}
