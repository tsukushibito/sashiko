//! The shadow of an arbitrarily tall forest can stretch to the horizon.
//! In plan view all possible casters still lie in a strip along the sun.
//! Bound its population once when the immutable placements are prepared.
use super::{DETAILED, NEAR_MOTION, PARTS, SHADOW_DISTANCE, Vec3, needles, pages};
use std::f64::consts::PI;

/// An LOD fade can double the number of visible meshes, while range
/// splitting and pine shoot replacement share fixed frame-wide limits.
pub(super) struct CameraBudget {
    pub(super) draws: usize,
    pub(super) motion: usize,
    pub(super) splits: usize,
}

impl CameraBudget {
    pub(super) fn new(sites: usize, has_needles: bool) -> Self {
        let splits = sites.min(pages::LIMIT) * pages::EXTRA;
        let extra = splits + if has_needles { needles::RESERVE } else { 0 };
        let draws = |count: usize| {
            let nearby = count.min(DETAILED);
            2 * (PARTS * nearby + count - nearby) + extra
        };
        Self {
            draws: draws(sites),
            motion: draws(sites.min(NEAR_MOTION)),
            splits,
        }
    }
}

const STEPS: usize = 32;
const DELTA: f64 = 0.5 * PI / STEPS as f64;
type Point = [f64; 2];
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn relative(center: Vec3, origin: Point) -> Point {
    [
        f64::from(center.x()) - origin[0],
        f64::from(center.z()) - origin[1],
    ]
}

pub(super) struct ShadowBudget {
    origin: Point,
    normals: [Point; STEPS],
    pub(super) limit: usize,
}

pub(super) struct Strip {
    origin: Point,
    normal: Point,
    offset: f64,
}

impl Strip {
    fn interval(&self, center: Vec3, radius: f32) -> [f64; 2] {
        let p = relative(center, self.origin);
        // |dot(p,n)-dot(p,snap(n))| <= length(p) * DELTA.
        // Enlarge by the same 1 m as Camera::casts, with a rounding guard.
        let margin =
            f64::from(SHADOW_DISTANCE + radius) + 1.125 + (p[0].abs() + p[1].abs()) * DELTA;
        let coordinate = dot(p, self.normal);
        [coordinate - margin, coordinate + margin]
    }
    pub(super) fn covers(&self, center: Vec3, radius: f32) -> bool {
        let [lo, hi] = self.interval(center, radius);
        lo <= self.offset && self.offset <= hi
    }
}

impl ShadowBudget {
    /// Each caster needs a crown. Detailed casters can also emit a stem
    /// and the outgoing projection of a transitioning crown.
    pub(super) fn draws(&self) -> usize {
        self.limit + 2 * self.limit.min(DETAILED)
    }

    pub(super) fn new(centers: impl Iterator<Item = (Vec3, f32)> + Clone) -> Self {
        let (min, max) = centers.clone().fold(
            ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
            |(lo, hi), (p, _)| {
                let v = relative(p, [0.; 2]);
                (
                    std::array::from_fn(|i| lo[i].min(v[i])),
                    std::array::from_fn(|i| hi[i].max(v[i])),
                )
            },
        );
        let origin = if min[0].is_finite() {
            std::array::from_fn(|i| 0.5 * (min[i] + max[i]))
        } else {
            [0.; 2]
        };
        let normals = std::array::from_fn(|i| {
            let (s, c) = (PI * i as f64 / STEPS as f64).sin_cos();
            [c, s]
        });
        let mut limit = 0;
        let mut ends = Vec::new();
        for normal in normals {
            ends.clear();
            let strip = Strip {
                origin,
                normal,
                offset: 0.,
            };
            for (p, r) in centers.clone() {
                let [lo, hi] = strip.interval(p, r);
                ends.push((lo, false));
                ends.push((hi, true));
            }
            // Closed intervals: at ties include all starts before any ends.
            ends.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let mut count = 0;
            for &(_, end) in &ends {
                if end {
                    count -= 1;
                } else {
                    count += 1;
                    limit = limit.max(count);
                }
            }
        }
        Self {
            origin,
            normals,
            limit,
        }
    }

    pub(super) fn strip(&self, eye: Vec3, sun: Vec3) -> Strip {
        let [x, z] = relative(sun, [0.; 2]);
        let horizontal = x.hypot(z);
        let mut n = if horizontal == 0. {
            [1., 0.]
        } else {
            [-z / horizontal, x / horizontal]
        };
        let mut normal = self.normals[0];
        for &v in &self.normals[1..] {
            if dot(v, n).abs() > dot(normal, n).abs() {
                normal = v;
            }
        }
        if dot(normal, n) < 0. {
            n = n.map(|s| -s);
        }
        // Use the *true* normal for the eye, so even an eye a long
        // way outside the stand cannot increase the quantisation error.
        let offset = dot(relative(eye, self.origin), n);
        Strip {
            origin: self.origin,
            normal,
            offset,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepared_limits_cover_clipped_fades_and_individual_shoots() {
        let empty = CameraBudget::new(0, false);
        assert_eq!([empty.draws, empty.motion, empty.splits], [0; 3]);
        for n in [
            1,
            pages::LIMIT - 1,
            pages::LIMIT,
            pages::LIMIT + 1,
            NEAR_MOTION,
            NEAR_MOTION + 1,
            DETAILED,
            DETAILED + 1,
        ] {
            let base = CameraBudget::new(n, false);
            let pine = CameraBudget::new(n, true);
            // One draw per side of each material fade plus a finite pool
            // of additional runs. The same runs can carry motion.
            let layers = (0..n).map(|i| if i < DETAILED { 4 } else { 2 });
            let runs = n.min(pages::LIMIT) * 2 * (pages::RUNS - 1);
            assert_eq!(base.splits, runs);
            assert_eq!(base.draws, layers.clone().sum::<usize>() + runs);
            assert_eq!(base.motion, layers.take(NEAR_MOTION).sum::<usize>() + runs);
            assert_eq!(pine.draws, base.draws + needles::RESERVE);
            assert_eq!(pine.motion, base.motion + needles::RESERVE);
            assert_eq!(pine.splits, base.splits);
        }
    }

    #[test]
    fn any_sun_strip_includes_all_potential_casters_and_fits_its_budget() {
        let points: Vec<_> = (-8_i32..=8)
            .flat_map(|z| {
                (-11_i32..=11).map(move |x| {
                    (
                        Vec3::new(9000. + x as f32 * 25., 53., -4200. + z as f32 * 32.),
                        (x - z).unsigned_abs() as f32,
                    )
                })
            })
            .collect();
        let plan = ShadowBudget::new(points.iter().copied());
        assert!(plan.limit > 0 && plan.limit < points.len() * 2 / 3);
        for step in 0..=360 {
            let (x, z) = (step as f32 * std::f32::consts::TAU / 360.).sin_cos();
            for distance in [0., 129., 15000.] {
                let eye = Vec3::new(9060. - x * distance, 17., -4267. - z * distance);
                for sun in [
                    Vec3::new(x, 0., z),
                    Vec3::Y,
                    Vec3::new(x * 0.001, 1., z * 0.001),
                ] {
                    let strip = plan.strip(eye, sun);
                    let mut count = 0;
                    for &(p, r) in &points {
                        let v = p - eye;
                        let separation = if sun == Vec3::Y {
                            v.x().hypot(v.z())
                        } else {
                            (v.x() * z - v.z() * x).abs()
                        };
                        if strip.covers(p, r) {
                            count += 1;
                        } else {
                            assert!(separation > SHADOW_DISTANCE + r + 1.);
                        }
                    }
                    assert!(count <= plan.limit);
                }
            }
        }
    }
    #[test]
    fn coincident_and_empty_placements_are_bounded() {
        for n in [0, 200, DETAILED, DETAILED + 1] {
            let budget = ShadowBudget::new(std::iter::repeat_n((Vec3::Y, 1.), n));
            assert_eq!(budget.limit, n);
            assert_eq!(
                budget.draws(),
                (0..n)
                    .map(|i| if i < DETAILED { 3 } else { 1 })
                    .sum::<usize>()
            );
        }
    }
}
