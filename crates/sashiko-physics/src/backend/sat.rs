//! Swept separating-axis test. Both shapes translate with constant orientation.
//! The normal points from the second shape towards the first.
use super::{
    Vec3,
    geometry::{Cuboid, Primitive, unit},
};

#[derive(Clone, Copy, Debug)]
pub(super) enum Feature {
    FaceA(usize),
    FaceB(usize),
    Edge(usize, usize),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Axis {
    pub normal: Vec3,
    /// Signed separation at the start, positive for a future collision.
    pub gap: f32,
    pub feature: Feature,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Impact {
    pub time: f32,
    pub axis: Axis,
}

struct Intervals {
    best: Axis,
    enter: f32,
    exit: f32,
    delta: Vec3,
    pad: f32,
}

impl Intervals {
    fn new(delta: Vec3, pad: f32) -> Self {
        Self {
            best: Axis {
                normal: Vec3::ZERO,
                gap: f32::NEG_INFINITY,
                feature: Feature::FaceA(0),
            },
            enter: 0.,
            exit: 1.,
            delta,
            pad,
        }
    }

    /// Each support plane clips the interval on which overlap is possible.
    fn plane(&mut self, normal: Vec3, gap: f32, feature: Feature) -> bool {
        let approach = -normal.dot(self.delta);
        let distance = gap - self.pad;
        if distance > 0. {
            if approach <= 0. {
                return false;
            }
            let enter = distance / approach;
            if enter > self.enter {
                self.enter = enter;
                self.best = Axis {
                    normal,
                    gap,
                    feature,
                };
            }
        } else {
            // Nearly parallel faces also produce edge cross products with
            // essentially the same axis. Keep the face manifold inside this
            // tolerance, but always clip the actual interval on every axis.
            let bias = if matches!(feature, Feature::Edge(_, _))
                && !matches!(self.best.feature, Feature::Edge(_, _))
            {
                self.pad * 0.5
            } else {
                0.
            };
            if self.enter == 0. && gap > self.best.gap + bias {
                self.best = Axis {
                    normal,
                    gap,
                    feature,
                };
            }
            if approach < 0. {
                self.exit = self.exit.min(distance / approach);
            }
        }
        self.enter <= self.exit
    }

    fn test(&mut self, a: Cuboid, b: Primitive, n: Vec3, feature: Feature) -> bool {
        let center = a.frame.center;
        let (lo, hi) = match b {
            Primitive::Box(b) => {
                let d = (b.frame.center - center).dot(n);
                let r = b.radius(n);
                (d - r, d + r)
            }
            Primitive::Triangle(t) => {
                let [p, q, r] = t.0.map(|x| (x - center).dot(n));
                (p.min(q).min(r), p.max(q).max(r))
            }
        };
        let radius = a.radius(n);
        self.plane(n, -hi - radius, feature) && self.plane(-n, lo - radius, feature)
    }
}

pub(super) fn cast(a: Cuboid, delta: Vec3, b: Primitive, pad: f32) -> Option<Impact> {
    let mut intervals = Intervals::new(delta, pad);
    let edges = match b {
        Primitive::Box(other) => {
            for (i, n) in other.frame.axes.into_iter().enumerate() {
                if !intervals.test(a, b, n, Feature::FaceB(i)) {
                    return None;
                }
            }
            other.frame.axes
        }
        Primitive::Triangle(triangle) => {
            if !intervals.test(a, b, unit(triangle.normal())?, Feature::FaceB(0)) {
                return None;
            }
            triangle.edges()
        }
    };
    for (i, n) in a.frame.axes.into_iter().enumerate() {
        if !intervals.test(a, b, n, Feature::FaceA(i)) {
            return None;
        }
    }
    for (i, v) in a.frame.axes.into_iter().enumerate() {
        for (j, w) in edges.into_iter().enumerate() {
            let cross = v.cross(w);
            if cross.dot(cross) <= 1.0e-12 * w.dot(w) {
                continue;
            }
            if let Some(n) = unit(cross)
                && !intervals.test(a, b, n, Feature::Edge(i, j))
            {
                return None;
            }
        }
    }
    Some(Impact {
        time: intervals.enter,
        axis: intervals.best,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{Pose3, geometry::Triangle};
    #[test]
    fn swept_interval_needs_overlap_in_time_on_every_axis() {
        let origin = Cuboid::new(Pose3::IDENTITY, Vec3::ONE);
        let target = Primitive::Box(Cuboid::new(
            Pose3::from_translation(Vec3::X * 6.),
            Vec3::ONE,
        ));
        assert!(cast(origin, Vec3::new(8., 6., 0.), target, 0.).is_none());
        let hit = cast(origin, Vec3::X * 8., target, 0.).unwrap();
        assert_eq!(hit.time, 0.5);
        assert_eq!(hit.axis.normal, -Vec3::X);
        let tri = Primitive::Triangle(Triangle([
            Vec3::new(-2., -4., -3.),
            Vec3::new(0., -4., 3.),
            Vec3::new(2., -4., -3.),
        ]));
        let hit = cast(origin, -Vec3::Y * 6., tri, 0.).unwrap();
        assert_eq!(hit.time, 0.5);
        assert_eq!(hit.axis.normal, Vec3::Y);
    }
}
