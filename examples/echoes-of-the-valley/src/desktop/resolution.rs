//! Optional budget for the GPU interval of a submitted scene graph.
//! Completions arrive asynchronously. Never use presentation or CPU time
//! to infer the cost of rendering pixels.
use super::Result;
use sashiko_renderer::{RenderScale, WindowRenderer, core::profiling::GpuTiming};

pub(super) struct Budget {
    target_ms: f64,
    levels: Vec<RenderScale>,
    active: usize,
    skip: u8,
    samples: [f64; 8],
    count: usize,
    headroom: u8,
    changes: u64,
}

impl Budget {
    pub fn new(target_ms: f64, ceiling: RenderScale) -> Result<Self> {
        if !target_ms.is_finite() || target_ms <= 0. {
            return Err("--target-gpu-ms expects a positive GPU time in milliseconds".into());
        }
        let mut levels = Vec::with_capacity(4);
        for p in [50, 67, 83] {
            if p < ceiling.as_percent() {
                levels.push(RenderScale::percent(p)?);
            }
        }
        let active = levels.len();
        levels.push(ceiling);
        Ok(Self {
            target_ms,
            levels,
            active,
            skip: 16,
            samples: [0.; 8],
            count: 0,
            headroom: 0,
            changes: 0,
        })
    }

    pub fn alternatives(&self) -> &[RenderScale] {
        &self.levels[..self.levels.len() - 1]
    }

    pub fn report(&self) {
        println!(
            "GPU graph target {:.2} ms, {} scale changes, final render scale {}%",
            self.target_ms,
            self.changes,
            self.levels[self.active].as_percent()
        );
    }

    pub fn observe(&mut self, renderer: &mut WindowRenderer, timing: GpuTiming) -> Result<()> {
        if let Some(next) = self.update(timing) {
            renderer.set_render_scale(next)?;
        }
        Ok(())
    }

    fn update(&mut self, timing: GpuTiming) -> Option<RenderScale> {
        let GpuTiming::Available { elapsed, .. } = timing else {
            return None;
        };
        if self.skip > 0 {
            self.skip -= 1;
            return None;
        }
        self.samples[self.count] = elapsed.as_secs_f64() * 1000.;
        self.count += 1;
        if self.count != self.samples.len() {
            return None;
        }
        self.count = 0;
        self.samples.sort_unstable_by(f64::total_cmp);
        let cost = (self.samples[3] + self.samples[4]) * 0.5;
        let next = if cost > self.target_ms * 1.04 && self.active > 0 {
            self.active - 1
        } else {
            let higher = self.levels.get(self.active + 1)?;
            let ratio =
                f64::from(higher.as_percent()) / f64::from(self.levels[self.active].as_percent());
            // Even if all work scales with pixel count, keep a margin for
            // the higher tier. Require three stable windows before raising.
            if cost * ratio * ratio > self.target_ms * 0.94 {
                self.headroom = 0;
                return None;
            }
            self.headroom += 1;
            if self.headroom < 3 {
                return None;
            }
            self.active + 1
        };
        self.active = next;
        self.changes += 1;
        self.headroom = 0;
        self.skip = 8; // Discard outstanding timings from the previous tier.
        Some(self.levels[next])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: u64) -> GpuTiming {
        GpuTiming::Available {
            elapsed: std::time::Duration::from_millis(value),
            timestamp_period_ns: 1.,
            valid_bits: 64,
        }
    }

    #[test]
    fn respects_ceiling_floor_and_rejects_outliers() {
        let cap = RenderScale::percent(75).unwrap();
        let mut b = Budget::new(10., cap).unwrap();
        for _ in 0..16 {
            assert!(b.update(ms(50)).is_none());
        }
        for t in [8, 8, 8, 50, 8, 8, 8, 8] {
            assert!(b.update(ms(t)).is_none());
        }
        for _ in 0..48 {
            b.update(GpuTiming::NotReady);
            b.update(ms(12));
        }
        assert_eq!(b.changes, 2);
        assert_eq!(b.levels[b.active].as_percent(), 50);
        for _ in 0..64 {
            b.update(ms(8));
        }
        assert_eq!(b.changes, 2);
        for _ in 0..96 {
            b.update(ms(4));
        }
        assert_eq!(b.changes, 4);
        assert_eq!(b.levels[b.active], cap);
        assert!(Budget::new(f64::NAN, cap).is_err());
        assert!(Budget::new(0., cap).is_err());
    }
}
