//! Distance between a vertical capsule spine and one convex primitive.
//! Conservative advancement uses a supporting plane, so each advance is a
//! lower bound on the remaining time to impact. A ball is a zero-length spine.
use super::{Bounds, Cuboid, Primitive, Triangle, length, unit};
use sashiko_math::Vec3;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Contact {
    pub point: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Round {
    pub center: Vec3,
    pub spine: f32,
    pub radius: f32,
}

impl Round {
    pub fn bounds(self) -> Bounds {
        Bounds::around(self.center, Vec3::ONE * self.radius + Vec3::Y * self.spine)
    }
    pub fn distance(self, target: Primitive) -> Contact {
        let axis = Vec3::Y * self.spine;
        let segment = [self.center - axis, self.center + axis];
        let mut contact = match target {
            Primitive::Box(b) => segment_box(segment, b),
            Primitive::Triangle(t) => segment_triangle(segment, t),
        };
        contact.distance -= self.radius;
        contact
    }

    pub fn cast(self, delta: Vec3, target: Primitive, stop_inside: bool) -> Option<(f32, Contact)> {
        let mut time = 0.;
        let speed = length(delta);
        for _ in 0..32 {
            let shape = Self {
                center: self.center + delta * time,
                ..self
            };
            let contact = shape.distance(target);
            let approach = -delta.dot(contact.normal);
            if time == 0. && stop_inside && contact.distance <= 0. {
                return Some((time, contact));
            }
            if approach <= speed * 1.0e-6 {
                return None;
            }
            if contact.distance <= 2.0e-6 {
                return Some((time, contact));
            }
            let next = time + contact.distance / approach;
            if time == 1. || next > 1. + 2.0e-6 {
                return None;
            }
            if time == next {
                return Some((time, contact));
            }
            time = next.min(1.);
        }
        None
    }
}

pub(super) fn segment_pair([a, b]: [Vec3; 2], [c, d]: [Vec3; 2]) -> (Vec3, Vec3) {
    let v = b - a;
    let w = d - c;
    let r = a - c;
    let vv = v.dot(v);
    let ww = w.dot(w);
    let vw = v.dot(w);
    let vr = v.dot(r);
    let wr = w.dot(r);
    if ww == 0. {
        let s = if vv > 0. {
            (-vr / vv).clamp(0., 1.)
        } else {
            0.
        };
        return (a + v * s, c);
    }
    let det = vv * ww - vw * vw;
    let mut s = if det > 0. {
        ((vw * wr - ww * vr) / det).clamp(0., 1.)
    } else {
        0.
    };
    let t = (vw * s + wr) / ww;
    if !(0. ..=1.).contains(&t) && vv > 0. {
        s = ((vw * t.clamp(0., 1.) - vr) / vv).clamp(0., 1.);
    }
    (a + v * s, c + w * t.clamp(0., 1.))
}

fn segment_triangle(segment: [Vec3; 2], tri: Triangle) -> Contact {
    let normal = unit(tri.normal()).unwrap_or(Vec3::Y);
    let [a, b, c] = tri.0;
    let heights = segment.map(|p| (p - a).dot(normal));
    let side = if heights[0] + heights[1] >= 0. {
        normal
    } else {
        -normal
    };
    if heights[0] * heights[1] < 0. {
        let p = segment[0] + (segment[1] - segment[0]) * (heights[0] / (heights[0] - heights[1]));
        if tri.contains_projection(p, normal) {
            return Contact {
                point: p,
                normal: side,
                distance: 0.,
            };
        }
    }
    let mut best = Contact {
        point: a,
        normal: side,
        distance: f32::INFINITY,
    };
    for (p, h) in segment.into_iter().zip(heights) {
        if h.abs() < best.distance && tri.contains_projection(p, normal) {
            best = Contact {
                point: p - normal * h,
                normal: if h < 0. { -normal } else { normal },
                distance: h.abs(),
            };
        }
    }
    for edge in [[a, b], [b, c], [c, a]] {
        let (p, q) = segment_pair(segment, edge);
        let distance = length(p - q);
        if distance < best.distance {
            best = Contact {
                point: q,
                normal: unit(p - q).unwrap_or(side),
                distance,
            };
        }
    }
    best
}

fn clamp_point(p: Vec3, half: Vec3) -> Vec3 {
    [0, 1, 2].map(|i| p[i].clamp(-half[i], half[i])).into()
}

fn segment_box(segment: [Vec3; 2], b: Cuboid) -> Contact {
    let [a, end] = segment.map(|p| b.frame.local(p));
    let v = end - a;
    let half = b.half;
    // Squared distance to the box is quadratic between successive crossings
    // of the six face planes. Minimize each piece, including its endpoints.
    let mut cuts = [0.; 8];
    let mut count = 2;
    cuts[1] = 1.;
    for i in 0..3 {
        if v[i] == 0. {
            continue;
        }
        for face in [-half[i], half[i]] {
            let s = (face - a[i]) / v[i];
            if s > 0. && s < 1. {
                cuts[count] = s;
                count += 1;
            }
        }
    }
    cuts[..count].sort_unstable_by(f32::total_cmp);
    let mut best = (f32::INFINITY, Vec3::ZERO, Vec3::ZERO);
    for window in cuts[..count].windows(2) {
        let mid = a + v * ((window[0] + window[1]) * 0.5);
        let mut r = 0.;
        let mut k = 0.;
        for i in 0..3 {
            if mid[i].abs() > half[i] {
                r += (half[i].copysign(mid[i]) - a[i]) * v[i];
                k += v[i] * v[i];
            }
        }
        let t = if k > 0. {
            (r / k).clamp(window[0], window[1])
        } else {
            window[0]
        };
        let p = a + v * t;
        let q = clamp_point(p, half);
        let d = p.distance_squared(q);
        if d < best.0 {
            best = (d, p, q);
        }
    }
    if let Some(n) = unit(best.1 - best.2) {
        return Contact {
            point: b.frame.point(best.2),
            normal: b.frame.rotate(n),
            distance: best.0.sqrt(),
        };
    }
    // The spine crosses the solid. Use the shortest face separation of
    // the whole spine, rather than an arbitrary point on an interior edge.
    let mut best = Contact {
        point: b.frame.center,
        normal: Vec3::Y,
        distance: f32::NEG_INFINITY,
    };
    for i in 0..3 {
        for sign in [-1., 1.] {
            let d = (sign * a[i]).min(sign * end[i]) - half[i];
            if d > best.distance {
                let mut p = clamp_point(if sign * a[i] < sign * end[i] { a } else { end }, half);
                p[i] = sign * half[i];
                best = Contact {
                    point: b.frame.point(p),
                    normal: b.frame.axes[i] * sign,
                    distance: d,
                };
            }
        }
    }
    best
}

// Test edges in ray space. Project shared vertices once by the same formula
// on either face. Intersecting each plane first and then testing the rounded
// hit point can reject both faces at a crease. Keep rays.comp.hlsl in sync.
#[inline]
fn covers_ray(t: Triangle, origin: Vec3, delta: Vec3) -> bool {
    let mut z = usize::from(delta[1].abs() > delta[0].abs());
    if delta[2].abs() > delta[z].abs() {
        z = 2;
    }
    let (x, y) = ((z + 1) % 3, (z + 2) % 3);
    let (sx, sy) = (delta[x] / delta[z], delta[y] / delta[z]);
    let [a, b, c] = t.0.map(|p| {
        let v = p - origin;
        [v[x] - sx * v[z], v[y] - sy * v[z]]
    });
    let edge = |a: [f32; 2], b: [f32; 2]| a[0] * b[1] - a[1] * b[0];
    let (u, v, w) = (edge(a, b), edge(b, c), edge(c, a));
    (u >= 0. && v >= 0. && w >= 0. || u <= 0. && v <= 0. && w <= 0.)
        && (u != 0. || v != 0. || w != 0.)
}

#[inline]
pub(crate) fn ray(origin: Vec3, delta: Vec3, target: Primitive) -> Option<(f32, Vec3)> {
    match target {
        Primitive::Triangle(t) => {
            let n = unit(t.normal())?;
            let v = n.dot(delta);
            if v == 0. {
                return None;
            }
            let time = (t.0[0] - origin).dot(n) / v;
            if !(0. ..=1.).contains(&time) || !covers_ray(t, origin, delta) {
                return None;
            }
            Some((time, if v > 0. { -n } else { n }))
        }
        Primitive::Box(b) => {
            let start = b.frame.local(origin);
            let v = b.frame.local_vector(delta);
            let mut enter: f32 = 0.;
            let mut exit: f32 = 1.;
            let mut normal = Vec3::ZERO;
            for i in 0..3 {
                if v[i] == 0. {
                    if start[i].abs() > b.half[i] {
                        return None;
                    }
                    continue;
                }
                let side = b.half[i].copysign(v[i]);
                let near = (-side - start[i]) / v[i];
                if near >= enter {
                    enter = near;
                    normal = b.frame.axes[i] * (-v[i].signum());
                }
                exit = exit.min((side - start[i]) / v[i]);
                if exit < enter {
                    return None;
                }
            }
            Some((enter, normal))
        }
    }
}
