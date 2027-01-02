use super::{Vec3, lerp, valid_point};

/// Convex hull of two spheres in world space.
#[derive(Clone, Copy, Debug)]
pub struct Capsule {
    pub a: Vec3,
    pub b: Vec3,
    pub radii: [f32; 2],
}

impl Capsule {
    pub fn sphere(center: Vec3, radius: f32) -> Self {
        Self {
            a: center,
            b: center,
            radii: [radius; 2],
        }
    }

    pub(super) fn valid(self) -> bool {
        valid_point(self.a)
            && valid_point(self.b)
            && self.radii.iter().all(|&r| r.is_finite() && r > 0.)
    }

    pub fn interpolate(self, end: Self, t: f32) -> Self {
        Self {
            a: lerp(self.a, end.a, t),
            b: lerp(self.b, end.b, t),
            radii: std::array::from_fn(|i| self.radii[i] * (1. - t) + end.radii[i] * t),
        }
    }

    /// Signed distance to the surface. Negative inside.
    pub fn distance(self, point: Vec3) -> f32 {
        Shape::new(self, 0.).closest(point).gap()
    }
}

struct Sample {
    offset: Vec3,
    radius: f32,
    t: f32,
}
impl Sample {
    fn gap(&self) -> f32 {
        self.offset.dot(self.offset).sqrt() - self.radius
    }
}

struct Shape {
    a: Vec3,
    axis: Vec3,
    inv_square: f32,
    slope: f32,
    radius: f32,
    dr: f32,
    contained_end: f32,
}
impl Shape {
    fn new(c: Capsule, margin: f32) -> Self {
        let axis = c.b - c.a;
        let square = axis.dot(axis);
        let dr = c.radii[1] - c.radii[0];
        // If one end contains the other the hull is just the larger sphere.
        if square <= dr * dr || !square.is_normal() {
            return Self {
                a: if dr > 0. { c.b } else { c.a },
                axis: Vec3::ZERO,
                inv_square: 0.,
                slope: 0.,
                radius: margin + c.radii[0].max(c.radii[1]),
                dr: 0.,
                contained_end: if dr > 0. { 1. } else { 0. },
            };
        }
        Self {
            a: c.a,
            axis,
            inv_square: square.recip(),
            slope: dr / (square - dr * dr).sqrt(),
            radius: c.radii[0] + margin,
            dr,
            contained_end: 0.,
        }
    }
    fn closest(&self, p: Vec3) -> Sample {
        let v = p - self.a;
        let mut t = if self.inv_square == 0. {
            self.contained_end
        } else {
            v.dot(self.axis) * self.inv_square
        };
        if self.slope != 0. {
            let radial = v - self.axis * t;
            t += self.slope * (radial.dot(radial) * self.inv_square).sqrt();
        }
        t = t.clamp(0., 1.);
        Sample {
            offset: v - self.axis * t,
            radius: self.radius + self.dr * t,
            t,
        }
    }
}

/// Bounds for both ends of a substep. Include corrections immediately:
/// one contact can push a particle into the next collider.
pub(super) struct Bounds {
    lo: glam::Vec3A,
    hi: glam::Vec3A,
}
impl Bounds {
    pub fn new(before: &[Vec3], predicted: &[Vec3]) -> Self {
        let mut bounds = Self {
            lo: glam::Vec3A::INFINITY,
            hi: glam::Vec3A::NEG_INFINITY,
        };
        for &p in before.iter().chain(predicted) {
            bounds.include(p);
        }
        bounds
    }
    pub fn include(&mut self, p: Vec3) {
        let v = glam::Vec3A::from_array(p.into());
        self.lo = self.lo.min(v);
        self.hi = self.hi.max(v);
    }
    pub fn misses(&self, s: &Sweep) -> bool {
        self.hi.cmplt(glam::Vec3A::from_array(s.low.into())).any()
            || self.lo.cmpgt(glam::Vec3A::from_array(s.high.into())).any()
    }
}

pub(super) struct Sweep {
    start: Capsule,
    end: Capsule,
    prior: Shape,
    shape: Shape,
    low: Vec3,
    high: Vec3,
    motion: f32,
    margin: f32,
}
impl Sweep {
    pub fn new(start: Capsule, end: Capsule, margin: f32) -> Self {
        let radius = start.radii.into_iter().chain(end.radii).fold(0., f32::max) + margin;
        let low = Vec3::from_array(std::array::from_fn(|i| {
            start.a[i].min(start.b[i]).min(end.a[i]).min(end.b[i]) - radius
        }));
        let high = Vec3::from_array(std::array::from_fn(|i| {
            start.a[i].max(start.b[i]).max(end.a[i]).max(end.b[i]) + radius
        }));
        let motion = start
            .a
            .distance_squared(end.a)
            .max(start.b.distance_squared(end.b))
            .sqrt()
            + (start.radii[0] - end.radii[0])
                .abs()
                .max((start.radii[1] - end.radii[1]).abs());
        Self {
            start,
            end,
            prior: Shape::new(start, margin),
            shape: Shape::new(end, margin),
            low,
            high,
            motion,
            margin,
        }
    }

    pub fn edge_correction(
        &self,
        p: Vec3,
        old: impl FnOnce() -> Vec3,
        recovery: f32,
    ) -> Option<Vec3> {
        if (0..3).any(|i| p[i] < self.low[i] || p[i] > self.high[i]) {
            return None;
        }
        let sample = self.shape.closest(p);
        let square = sample.offset.dot(sample.offset);
        if square >= sample.radius * sample.radius || square == 0. {
            return None;
        }
        let allowed = (self.prior.closest(old()).gap() + recovery).min(0.);
        let length = square.sqrt();
        let depth = sample.radius - length + allowed;
        (depth > 0.).then(|| sample.offset * (depth / length))
    }
    pub fn resolve(
        &self,
        old: Vec3,
        p: &mut Vec3,
        friction: f32,
        recovery: f32,
        bounds: &mut Bounds,
    ) {
        for i in 0..3 {
            if (p[i] < self.low[i] && old[i] < self.low[i])
                || (p[i] > self.high[i] && old[i] > self.high[i])
            {
                return;
            }
        }
        let now = self.shape.closest(*p);
        let travel = *p - old;
        // Skip the sweep for a slow, separated pair. Use squared distances
        // before computing any lengths or normalising a contact normal.
        let square = now.offset.dot(now.offset);
        let inside = square < now.radius * now.radius;
        let threshold = (0.5 * now.radius - self.motion).max(0.);
        if !inside && travel.dot(travel) < threshold * threshold {
            return;
        }
        let range = travel.dot(travel).sqrt() + self.motion;
        let prior = self.prior.closest(old);
        let gap = prior.gap();
        let length = square.sqrt();
        let mut normal = if length > 0. {
            now.offset / length
        } else {
            Vec3::ZERO
        };
        let mut t = now.t;
        let mut depth = now.radius - length;
        if gap < 0. {
            // Preserve the side on which the particle started. Bleed off only
            // the pre-existing overlap at a limited speed, not new intrusion.
            if prior.offset.dot(normal) < 0. {
                normal = prior.offset.normalize_or_zero();
                t = prior.t;
                depth = self.entry_depth(*p, t, normal);
            }
            depth += (gap + recovery).min(0.);
        } else if range > 0. && gap <= range {
            // Conservative advancement against linearly moving endpoints.
            // Use the entry plane if the particle crossed to the far side.
            let mut time = gap / range;
            for _ in 0..10 {
                if time >= 1. {
                    break;
                }
                let shape = Shape::new(self.start.interpolate(self.end, time), self.margin);
                let sample = shape.closest(old + travel * time);
                let d = sample.gap();
                if d < 1e-5 {
                    let entry = sample.offset.normalize_or_zero();
                    if entry.dot(normal) < 0. || !inside {
                        normal = entry;
                        t = sample.t;
                        depth = self.entry_depth(*p, t, normal);
                    }
                    break;
                }
                time += d / range;
            }
        }
        if depth <= 0. {
            return;
        }
        if normal == Vec3::ZERO {
            normal = self.shape.axis.cross(Vec3::Y).normalize_or_zero();
            if normal == Vec3::ZERO {
                normal = Vec3::X;
            }
        }
        let body = lerp(self.end.a - self.start.a, self.end.b - self.start.b, t);
        project(p, travel - body, normal, depth, friction);
        bounds.include(*p);
    }

    fn entry_depth(&self, p: Vec3, t: f32, normal: Vec3) -> f32 {
        let center = lerp(self.end.a, self.end.b, t);
        self.margin + self.end.radii[0] * (1. - t) + self.end.radii[1] * t
            - (p - center).dot(normal)
    }
}

pub(super) fn project(p: &mut Vec3, relative: Vec3, normal: Vec3, depth: f32, friction: f32) {
    let tangent = relative - normal * relative.dot(normal);
    let max = friction * depth;
    let square = tangent.dot(tangent);
    let slip = if square > max * max {
        tangent * (max / square.sqrt())
    } else {
        tangent
    };
    *p += normal * depth - slip;
}
