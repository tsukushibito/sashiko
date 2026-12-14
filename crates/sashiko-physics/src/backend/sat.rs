//! Swept separating-axis test. Both shapes translate with constant orientation.
//! The normal points from the second shape towards the first.
use super::{
    Vec3,
    geometry::{Cuboid, Primitive, unit},
};
use glam::Vec4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    fn consider(&mut self, normal: Vec3, gap: f32, feature: Feature) {
        // Nearly parallel faces also produce edge cross products with
        // essentially the same axis. Keep the face manifold inside this
        // tolerance. This bias never changes the swept interval.
        let bias = if matches!(feature, Feature::Edge(_, _))
            && !matches!(self.best.feature, Feature::Edge(_, _))
        {
            self.pad * 0.5
        } else {
            0.
        };
        if gap > self.best.gap + bias {
            self.best = Axis {
                normal,
                gap,
                feature,
            };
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
            if self.enter == 0. {
                self.consider(normal, gap, feature);
            }
            if approach < 0. {
                self.exit = self.exit.min(distance / approach);
            }
        }
        self.enter <= self.exit
    }

    #[inline(always)]
    fn test<const OVERLAP: bool>(
        &mut self,
        a: Cuboid,
        b: Primitive,
        n: Vec3,
        feature: Feature,
    ) -> bool {
        let center = a.frame.center;
        let (lo, hi) = match b {
            Primitive::Box(b) => {
                let d = (b.frame.center - center).dot(n);
                let r = b.radius(n);
                if OVERLAP {
                    // At t = 0 only the closer of the two opposing
                    // planes can win. Preserve the full test's tie order.
                    let gap = (d.abs() - r) - a.radius(n);
                    if gap > self.pad {
                        return false;
                    }
                    self.consider(if d > 0. { -n } else { n }, gap, feature);
                    return true;
                }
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

// For a broad, axis-aligned support, prove that its face already gives
// minimum separation. The deepest vertex projects into the face, with a
// margin larger than the penetration. Any shorter translation leaves that
// vertex inside B. If separated within the skin, its closest point on B
// instead bounds the gap on every other axis. Outside this case (including
// future impacts) test all the remaining axes.
fn interior(a: Cuboid, b: Cuboid, axis: Axis) -> bool {
    let Feature::FaceB(i) = axis.feature else {
        return false;
    };
    let depth = (-axis.gap).max(0.);
    let j = (i + 1) % 3;
    let k = (i + 2) % 3;
    let offset = a.frame.center - b.frame.center;
    let extent = a.half.x() + a.half.y() + a.half.z();
    depth < b.half[i]
        && offset[j].abs() + extent + depth < b.half[j]
        && offset[k].abs() + extent + depth < b.half[k]
}

// At t = 0 the closest face already decides overlap. Keep the
// ordinary X, Y, Z tie order. Both frames must be axis-aligned.
#[inline]
pub(super) fn aligned_axis(a: Cuboid, b: Cuboid, pad: f32) -> Option<Axis> {
    let offset = a.frame.center - b.frame.center;
    let gaps = super::geometry::abs(offset) - b.half - a.half;
    let i = if gaps.y() > gaps.x() { 1 } else { 0 };
    let i = if gaps.z() > gaps[i] { 2 } else { i };
    let n = super::geometry::AXES[i];
    (gaps[i] <= pad).then_some(Axis {
        normal: if offset[i] < 0. { -n } else { n },
        gap: gaps[i],
        feature: Feature::FaceB(i),
    })
}

pub(super) fn cast(a: Cuboid, delta: Vec3, b: Primitive, pad: f32) -> Option<Impact> {
    // Most persistent box pairs already overlap. In that case the
    // common interval contains zero, with no need to compute exit times.
    // On a separating axis, restart with swept clipping on every axis.
    if matches!(b, Primitive::Box(_))
        && let Some(hit) = axes::<true>(a, delta, b, pad)
    {
        return Some(hit);
    }
    axes::<false>(a, delta, b, pad)
}

// Pack one axis per SIMD lane. Duplicating the first lane leaves both
// any() tests and the scalar X, Y, Z tie order unchanged.
#[inline(always)]
fn columns(axes: [Vec3; 3]) -> [Vec4; 3] {
    std::array::from_fn(|i| Vec4::new(axes[0][i], axes[1][i], axes[2][i], axes[0][i]))
}

#[inline(always)]
fn project([x, y, z]: [Vec4; 3], a: Cuboid, b: Cuboid) -> (Vec4, Vec4, Vec4) {
    let dot = |v: Vec3| x * v.x() + y * v.y() + z * v.z();
    let radius = |c: Cuboid| {
        let [i, j, k] = c.frame.axes.map(dot);
        i.abs() * c.half.x() + j.abs() * c.half.y() + k.abs() * c.half.z()
    };
    (dot(b.frame.center - a.frame.center), radius(b), radius(a))
}

// For an overlap test the winning face is the one with the largest
// initial gap. Sweeps must clip the time interval on every face.
#[inline(always)]
fn face_overlap(
    a: Cuboid,
    b: Cuboid,
    axes: [Vec3; 3],
    feature: impl FnOnce(usize) -> Feature,
    intervals: &mut Intervals,
) -> bool {
    let (d, rb, ra) = project(columns(axes), a, b);
    let gap = (d.abs() - rb) - ra;
    if gap.cmpgt(Vec4::splat(intervals.pad)).any() {
        return false;
    }
    let i = usize::from(gap[1] > gap[0]);
    let i = if gap[2] > gap[i] { 2 } else { i };
    intervals.consider(
        if d[i] > 0. { -axes[i] } else { axes[i] },
        gap[i],
        feature(i),
    );
    true
}

fn axes<const OVERLAP: bool>(a: Cuboid, delta: Vec3, b: Primitive, pad: f32) -> Option<Impact> {
    let mut intervals = Intervals::new(delta, pad);
    let edges = match b {
        Primitive::Box(other) => {
            let aligned =
                other.frame.axes == super::geometry::AXES && a.frame.axes == super::geometry::AXES;
            if aligned && OVERLAP {
                return aligned_axis(a, other, pad).map(|axis| Impact { time: 0., axis });
            }
            if OVERLAP && other.frame.axes != super::geometry::AXES {
                if !face_overlap(a, other, other.frame.axes, Feature::FaceB, &mut intervals) {
                    return None;
                }
            } else {
                for (i, n) in other.frame.axes.into_iter().enumerate() {
                    if !intervals.test::<OVERLAP>(a, b, n, Feature::FaceB(i)) {
                        return None;
                    }
                }
            }
            // Axis-aligned cuboids share all three face axes. Their nonzero
            // edge crosses only repeat those same clipping planes.
            if aligned
                || (other.frame.axes == super::geometry::AXES
                    && intervals.enter == 0.
                    && interior(a, other, intervals.best))
            {
                return Some(Impact {
                    time: intervals.enter,
                    axis: intervals.best,
                });
            }
            other.frame.axes
        }
        Primitive::Triangle(triangle) => {
            if !intervals.test::<OVERLAP>(a, b, unit(triangle.normal())?, Feature::FaceB(0)) {
                return None;
            }
            triangle.edges()
        }
    };
    if OVERLAP && let Primitive::Box(other) = b {
        if !face_overlap(a, other, a.frame.axes, Feature::FaceA, &mut intervals) {
            return None;
        }
    } else {
        for (i, n) in a.frame.axes.into_iter().enumerate() {
            if !intervals.test::<OVERLAP>(a, b, n, Feature::FaceA(i)) {
                return None;
            }
        }
    }
    // Prisms with a common coordinate axis have no additional edge
    // directions. Crossing two in-plane edges repeats the extrusion
    // axis. Crossing an in-plane edge with that axis repeats a face.
    if let Primitive::Box(other) = b
        && (0..3).any(|k| a.frame.aligned_on(k) && other.frame.aligned_on(k))
    {
        return Some(Impact {
            time: intervals.enter,
            axis: intervals.best,
        });
    }
    if let Primitive::Box(b) = b {
        return box_edges::<OVERLAP>(a, b, &mut intervals).then_some(Impact {
            time: intervals.enter,
            axis: intervals.best,
        });
    }
    for (i, v) in a.frame.axes.into_iter().enumerate() {
        for (j, w) in edges.into_iter().enumerate() {
            let cross = v.cross(w);
            if cross.dot(cross) <= 1.0e-12 * w.dot(w) {
                continue;
            }
            if let Some(n) = unit(cross)
                && !intervals.test::<OVERLAP>(a, b, n, Feature::Edge(i, j))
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

// Three independent separating axes for each edge of the first box.
// Both overlap and sweep use the same normalized edge projections.
fn box_edges<const OVERLAP: bool>(a: Cuboid, b: Cuboid, intervals: &mut Intervals) -> bool {
    let [x, y, z] = columns(b.frame.axes);
    let tiny = (x * x + y * y + z * z) * 1e-12;
    for (i, v) in a.frame.axes.into_iter().enumerate() {
        let u = z * v.y() - y * v.z();
        let t = x * v.z() - z * v.x();
        let w = y * v.x() - x * v.y();
        let len = u * u + t * t + w * w;
        let valid = len.cmpgt(tiny);
        let d = Vec4::select(valid, len, Vec4::ONE).map(f32::sqrt);
        let [u, t, w] = [u, t, w].map(|a| a / d);
        let (dist, rb, ra) = project([u, t, w], a, b);
        if !OVERLAP {
            // Clip along both normals in the original order. A parallel
            // pair of edges contributes no separating axis.
            for j in 0..3 {
                if valid.bitmask() & (1 << j) == 0 {
                    continue;
                }
                let n = Vec3::new(u[j], t[j], w[j]);
                let f = Feature::Edge(i, j);
                if !intervals.plane(n, -(dist[j] + rb[j]) - ra[j], f)
                    || !intervals.plane(-n, (dist[j] - rb[j]) - ra[j], f)
                {
                    return false;
                }
            }
            continue;
        }
        let gap = Vec4::select(
            valid,
            (dist.abs() - rb) - ra,
            Vec4::splat(f32::NEG_INFINITY),
        );
        if gap.cmpgt(Vec4::splat(intervals.pad)).any() {
            return false;
        }
        if gap.cmpgt(Vec4::splat(intervals.best.gap)).any() {
            for j in 0..3 {
                let n = Vec3::new(u[j], t[j], w[j]);
                intervals.consider(
                    if dist[j] > 0. { -n } else { n },
                    gap[j],
                    Feature::Edge(i, j),
                );
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{Pose3, geometry::Triangle};

    // Exercise the scalar interval clipper on every axis, including
    // separating edges whose intervals only meet at a future impact.
    fn scalar_sweep(a: Cuboid, delta: Vec3, b: Cuboid, pad: f32) -> Option<Impact> {
        let mut clip = Intervals::new(delta, pad);
        let mut test = |n, feature| {
            clip.test::<false>(a, Primitive::Box(b), n, feature)
                .then_some(())
        };
        for (i, n) in b.frame.axes.into_iter().enumerate() {
            test(n, Feature::FaceB(i))?;
        }
        for (i, n) in a.frame.axes.into_iter().enumerate() {
            test(n, Feature::FaceA(i))?;
        }
        for (i, v) in a.frame.axes.into_iter().enumerate() {
            for (j, w) in b.frame.axes.into_iter().enumerate() {
                let cross = v.cross(w);
                if cross.dot(cross) > 1e-12 * w.dot(w) {
                    test(unit(cross).unwrap(), Feature::Edge(i, j))?;
                }
            }
        }
        Some(Impact {
            time: clip.enter,
            axis: clip.best,
        })
    }

    #[test]
    fn box_contacts_and_sweeps_match_scalar_clipping() {
        use sashiko_math::Rotation3;
        let mut seed = 57u32;
        let mut sample = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 8388608. - 1.
        };
        let mut contacts = 0;
        let mut future_edges = 0;
        for i in 0..2048 {
            let mut box_at = |center, rotated| {
                let q = if rotated {
                    Rotation3::from_unnormalized([sample(), sample(), sample(), 1.]).unwrap()
                } else {
                    Rotation3::IDENTITY
                };
                Cuboid::new(Pose3::new(center, q), Vec3::new(0.5, 0.4, 0.6))
            };
            let a = box_at(Vec3::ZERO, i % 2 == 0);
            let mut b = box_at(Vec3::ZERO, i % 4 < 2);
            b.frame.center = Vec3::new(sample(), sample(), sample()) * 1.2;
            let delta = Vec3::new(sample(), sample(), sample()) * 3.;
            let packed = cast(a, delta, Primitive::Box(b), 0.001);
            let reference = scalar_sweep(a, delta, b, 0.001);
            assert_eq!(packed.is_some(), reference.is_some(), "{i}");
            if let (Some(hit), Some(full)) = (packed, reference) {
                assert_eq!(hit.time.to_bits(), full.time.to_bits(), "{i}");
                assert_eq!(hit.axis.normal, full.axis.normal, "{i}");
                assert_eq!(hit.axis.feature, full.axis.feature, "{i}");
                assert_eq!(hit.axis.gap.to_bits(), full.axis.gap.to_bits(), "{i}");
                contacts += usize::from(hit.time == 0.);
                future_edges +=
                    usize::from(hit.time > 0. && matches!(hit.axis.feature, Feature::Edge(..)));
            }
        }
        assert!(contacts > 500 && future_edges > 0);
    }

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
