//! Geometry shared by queries, broad phase and contact generation. Keep the
//! order of scalar arithmetic fixed, including for quaternion products.
use sashiko_math::{Pose3, Vec3};

pub(super) mod contacts;
pub(super) mod distance;
pub(super) mod sat;

pub(super) fn finite(v: Vec3) -> bool {
    v.to_array().into_iter().all(f32::is_finite)
}

pub(super) fn length(v: Vec3) -> f32 {
    v.dot(v).sqrt()
}

pub(super) fn unit(v: Vec3) -> Option<Vec3> {
    let l = length(v);
    if l > 0. && l.is_finite() {
        Some(v / l)
    } else {
        None
    }
}

fn min(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x().min(b.x()), a.y().min(b.y()), a.z().min(b.z()))
}

fn max(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x().max(b.x()), a.y().max(b.y()), a.z().max(b.z()))
}

pub(super) fn abs(v: Vec3) -> Vec3 {
    Vec3::new(v.x().abs(), v.y().abs(), v.z().abs())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bounds {
    pub lo: Vec3,
    pub hi: Vec3,
}

impl Bounds {
    pub fn around(c: Vec3, half: Vec3) -> Self {
        Self {
            lo: c - half,
            hi: c + half,
        }
    }

    pub fn union(self, b: Self) -> Self {
        Self {
            lo: min(self.lo, b.lo),
            hi: max(self.hi, b.hi),
        }
    }

    pub fn expanded(self, pad: f32) -> Self {
        Self {
            lo: self.lo - Vec3::ONE * pad,
            hi: self.hi + Vec3::ONE * pad,
        }
    }

    pub fn translated(self, delta: Vec3) -> Self {
        Self {
            lo: self.lo + delta,
            hi: self.hi + delta,
        }
    }

    pub fn swept(self, delta: Vec3) -> Self {
        self.union(self.translated(delta))
    }

    pub fn overlaps(self, rhs: Self) -> bool {
        (0..3).all(|i| self.lo[i] <= rhs.hi[i] && self.hi[i] >= rhs.lo[i])
    }

    pub fn center(self) -> Vec3 {
        (self.lo + self.hi) * 0.5
    }

    pub fn half(self) -> Vec3 {
        (self.hi - self.lo) * 0.5
    }
}

pub(super) const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub center: Vec3,
    pub axes: [Vec3; 3],
}

impl Frame {
    #[inline]
    pub fn new(pose: Pose3) -> Self {
        if pose.rotation == sashiko_math::Rotation3::IDENTITY {
            return Self {
                center: pose.translation,
                axes: AXES,
            };
        }
        let [x, y, z, w] = <[f32; 4]>::from(pose.rotation);
        // Rotate the three basis vectors with the same ordered cross
        // products, omitting the terms multiplied by zero.
        let [xx, yy, zz] = [x + x, y + y, z + z];
        let axes = [
            Vec3::new(1. + (-y * yy - z * zz), zz * w + x * yy, -yy * w + x * zz),
            Vec3::new(-zz * w + y * xx, 1. + (-z * zz - x * xx), xx * w + y * zz),
            Vec3::new(yy * w + z * xx, -xx * w + z * yy, 1. + (-x * xx - y * yy)),
        ];
        Self {
            center: pose.translation,
            axes,
        }
    }

    #[inline]
    pub fn aligned_on(self, i: usize) -> bool {
        self.axes[i] == AXES[i]
            && self.axes[(i + 1) % 3][i] == 0.
            && self.axes[(i + 2) % 3][i] == 0.
    }

    pub fn rotate(self, v: Vec3) -> Vec3 {
        self.axes[0] * v.x() + self.axes[1] * v.y() + self.axes[2] * v.z()
    }

    pub fn point(self, p: Vec3) -> Vec3 {
        self.center + self.rotate(p)
    }

    pub fn local_vector(self, v: Vec3) -> Vec3 {
        self.axes.map(|a| a.dot(v)).into()
    }

    pub fn local(self, p: Vec3) -> Vec3 {
        self.local_vector(p - self.center)
    }

    pub fn local_bounds(self, b: Bounds) -> Bounds {
        let half = b.half();
        Bounds::around(
            self.local(b.center()),
            self.axes.map(|a| abs(a).dot(half)).into(),
        )
    }

    pub fn world_bounds(self, b: Bounds) -> Bounds {
        let half = b.half();
        let [x, y, z] = self.axes;
        Bounds::around(
            self.point(b.center()),
            abs(x) * half.x() + abs(y) * half.y() + abs(z) * half.z(),
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Cuboid {
    pub frame: Frame,
    pub half: Vec3,
}

impl Cuboid {
    #[inline]
    pub fn new(pose: Pose3, half: Vec3) -> Self {
        Self {
            frame: Frame::new(pose),
            half,
        }
    }

    pub fn bounds(self) -> Bounds {
        self.frame
            .world_bounds(Bounds::around(Vec3::ZERO, self.half))
    }

    pub fn radius(self, n: Vec3) -> f32 {
        abs(self.frame.local_vector(n)).dot(self.half)
    }

    pub fn support(self, n: Vec3) -> Vec3 {
        let mut p = self.frame.center;
        for (i, axis) in self.frame.axes.into_iter().enumerate() {
            p += axis * self.half[i].copysign(axis.dot(n));
        }
        p
    }

    pub fn closest(self, p: Vec3) -> Vec3 {
        self.frame
            .point(min(max(self.frame.local(p), -self.half), self.half))
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Triangle(pub [Vec3; 3]);

impl Triangle {
    pub fn edges(self) -> [Vec3; 3] {
        let [a, b, c] = self.0;
        [b - a, c - b, a - c]
    }

    pub fn normal(self) -> Vec3 {
        let [a, b, c] = self.0;
        (b - a).cross(c - a)
    }

    pub fn bounds(self) -> Bounds {
        let [a, b, c] = self.0;
        Bounds {
            lo: min(min(a, b), c),
            hi: max(max(a, b), c),
        }
    }

    pub fn transformed(self, f: Frame) -> Self {
        Self(self.0.map(|p| f.point(p)))
    }

    pub fn contains_projection(self, point: Vec3, normal: Vec3) -> bool {
        let [a, b, c] = self.0;
        (b - a).cross(point - a).dot(normal) >= 0.
            && (c - b).cross(point - b).dot(normal) >= 0.
            && (a - c).cross(point - c).dot(normal) >= 0.
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Primitive {
    Box(Cuboid),
    Triangle(Triangle),
}
