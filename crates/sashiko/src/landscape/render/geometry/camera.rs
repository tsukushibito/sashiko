//! Common view bounds for landscape geometry and directional shadow casters.
use super::{FOCAL, Lens, SHADOW_DISTANCE, Vec3};

/// Per-camera placement history. The last recorded plan is not necessarily
/// the one submitted. Promote it only when its graph was accepted.
pub(super) struct PlanHistory<T> {
    recorded: Option<u64>,
    accepted: Box<[T]>,
    pub(super) current: Box<[T]>,
}

impl<T: Copy + Default> PlanHistory<T> {
    pub(super) fn new(count: usize) -> Self {
        let slots = || vec![T::default(); count].into_boxed_slice();
        Self {
            recorded: None,
            accepted: slots(),
            current: slots(),
        }
    }

    pub(super) fn cut(&mut self) {
        if self.recorded.take().is_some() {
            self.accepted.fill(T::default());
        }
    }

    pub(super) fn begin(&mut self, previous: Option<u64>, current: u64) {
        if previous.is_none() {
            self.cut();
        } else if previous == self.recorded {
            std::mem::swap(&mut self.accepted, &mut self.current);
        }
        self.recorded = Some(current);
    }

    /// Called once per placement during culling. A cancelled or partial
    /// recording is overwritten in place without another pass over the forest.
    pub(super) fn start(&mut self, index: usize, active: bool) -> &mut T {
        let slot = &mut self.current[index];
        *slot = if active {
            self.accepted[index]
        } else {
            T::default()
        };
        slot
    }
}

#[derive(Clone, Copy)]
pub(in crate::landscape::render) struct Camera {
    pub(in crate::landscape::render) eye: Vec3,
    axes: [Vec3; 3],
    slopes: [f32; 2],
    norms: [f32; 2],
    far: f32,
    pub(super) focal: f32,
    sun: Option<Vec3>,
}
impl Camera {
    pub(in crate::landscape::render) fn new(
        lens: Lens,
        [width, height]: [u32; 2],
        sun: Option<Vec3>,
    ) -> Self {
        let focal = 0.5 * FOCAL * height as f32;
        // Include temporal jitter and raster sample positions at the edge.
        let slopes = [width, height].map(|n| (0.5 * n as f32 + 2.) / focal);
        Self {
            eye: lens.eye,
            axes: lens.axes(),
            slopes,
            norms: slopes.map(|s| s.hypot(1.)),
            far: lens.far_m,
            focal,
            sun,
        }
    }
    pub(super) fn forward(&self) -> Vec3 {
        self.axes[2]
    }

    /// Normals through the eye, padded for jitter like the sphere test.
    pub(super) fn planes(&self) -> [Vec3; 5] {
        let [across, up, forward] = self.axes;
        let [dx, dy] = self.slopes.map(|s| forward * s);
        [forward, dx + across, dx - across, dy + up, dy - up]
    }

    // Expand the six planes to test intersection, shrink for full containment.
    fn clip(&self, p: Vec3, margin: f32) -> Option<f32> {
        let v = p - self.eye;
        let depth = v.dot(self.axes[2]);
        if depth + margin < 0.075
            || depth - margin > self.far
            || (0..2).any(|i| {
                v.dot(self.axes[i]).abs() > self.slopes[i] * depth + self.norms[i] * margin
            })
        {
            return None;
        }
        Some(depth)
    }
    pub(super) fn depth(&self, p: Vec3, radius: f32) -> Option<f32> {
        self.clip(p, radius).map(|z| z - radius)
    }
    pub(super) fn contains_sphere(&self, center: Vec3, radius: f32) -> bool {
        self.clip(center, -radius).is_some()
    }
    // VSM requests come from visible depths within SHADOW_DISTANCE of
    // the eye. Sweep the caster toward those receivers along the sunlight.
    // First intersect the range sphere, then clip that interval against
    // each frustum half-space expanded by the caster and filter footprint.
    pub(in crate::landscape::render) fn casts(&self, p: Vec3, radius: f32) -> bool {
        let Some(sun) = self.sun else {
            return false;
        };
        let radius = radius + 1.;
        let v = p - self.eye;
        let closest = v.dot(sun);
        let q = v - sun * closest;
        let d = (SHADOW_DISTANCE + radius).powi(2) - q.dot(q);
        if d < 0. {
            return false;
        }
        let mut enter = (closest - d.sqrt()).max(0.);
        let mut leave = closest + d.sqrt();
        if leave < enter {
            return false;
        }
        let f = self.axes[2];
        let mut clip = |normal: Vec3, pad: f32| {
            let origin = v.dot(normal) + pad;
            let k = sun.dot(normal);
            if k > 0. {
                leave = leave.min(origin / k);
            } else if k < 0. {
                enter = enter.max(origin / k);
            } else if origin < 0. {
                return false;
            }
            leave >= enter
        };
        clip(f, radius)
            && (0..2).all(|i| {
                let a = f * self.slopes[i];
                let pad = radius * self.norms[i];
                clip(a + self.axes[i], pad) && clip(a - self.axes[i], pad)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_wholly_visible_trees_can_skip_branch_clipping() {
        let lens = Lens::look([0.; 3], [0., 0., -1.]);
        let view = Camera::new(lens, [1920, 1080], None);
        let depth = 10.;
        let center = -Vec3::Z * depth;
        assert!(view.contains_sphere(center, 1.));
        for i in 0..2 {
            for sign in [-1., 1.] {
                let edge = center + view.axes[i] * (sign * view.slopes[i] * depth);
                assert!(view.depth(edge, 1.).is_some());
                assert!(!view.contains_sphere(edge, 1.));
            }
        }
        assert!(!view.contains_sphere(-Vec3::Z, 1.));
        assert!(!view.contains_sphere(-Vec3::Z * view.far, 1.));
    }

    #[test]
    fn swept_caster_keeps_occluders_behind_the_eye_and_rejects_unrelated_rocks() {
        let lens = Lens::look([0.; 3], [0., 0., -1.]);
        for sun in [
            Vec3::Z,
            Vec3::X,
            Vec3::Y,
            Vec3::new(-1., 0.4, -0.3).normalize_or_zero(),
        ] {
            let view = Camera::new(lens, [1920, 1080], Some(sun));
            for d in [1., 10., 48.] {
                for p in [Vec3::new(0., 0., -d), Vec3::new(-0.87 * d, 0.36 * d, -d)] {
                    assert!(view.depth(p, 0.001).is_some());
                    for t in [0., 30., 150.] {
                        assert!(view.casts(p + sun * t, 0.001));
                    }
                }
            }
            assert!(!view.casts(-sun * 110., 2.));
        }
        let camera = Camera::new(lens, [1920, 1080], Some(Vec3::Z));
        assert!(camera.depth(Vec3::Z * 4., 1.).is_none());
        assert!(camera.casts(Vec3::Z * 4., 1.));
        assert!(!camera.casts(Vec3::X * 99., 2.));
        assert!(camera.depth(Vec3::Z, 3.).is_some());
    }
}
