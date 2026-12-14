//! A clipping manifold for face contacts and closest points for edge contacts.
use super::{
    Vec3,
    distance::segment_pair,
    geometry::{Cuboid, Primitive, Triangle},
    sat::Feature,
};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Witness {
    pub point: Vec3,
    pub gap: f32,
}

pub(super) struct Patch {
    pub points: [Witness; 4],
    pub count: usize,
}

impl Patch {
    fn single(point: Vec3, gap: f32) -> Self {
        Self {
            points: [Witness { point, gap }; 4],
            count: 1,
        }
    }
}

// Exact convex clipping needs eight vertices. At a rounded coplanar edge
// classifications can alternate. A pass emits at most n + floor(n/2)
// vertices even then. Four planes give 4 -> 6 -> 9 -> 13 -> 19.
const CLIP_CAPACITY: usize = 19;
#[derive(Clone, Copy)]
struct Polygon {
    p: [Vec3; CLIP_CAPACITY],
    count: usize,
}

impl Polygon {
    fn push(&mut self, p: Vec3) {
        self.p[self.count] = p;
        self.count += 1;
    }
    fn empty() -> Self {
        Self {
            p: [Vec3::ZERO; CLIP_CAPACITY],
            count: 0,
        }
    }

    fn face(b: Cuboid, i: usize, toward: Vec3) -> Self {
        let axes = b.frame.axes;
        let c = b.frame.center + axes[i] * b.half[i].copysign(axes[i].dot(toward));
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        let u = axes[j] * b.half[j];
        let v = axes[k] * b.half[k];
        let mut face = Self::empty();
        for p in [c - u - v, c + u - v, c + u + v, c - u + v] {
            face.push(p);
        }
        face
    }

    fn triangle(t: Triangle) -> Self {
        let mut face = Self::empty();
        for p in t.0 {
            face.push(p);
        }
        face
    }

    fn incident(b: Cuboid, toward: Vec3) -> Self {
        let d = b.frame.local_vector(toward);
        let i = (1..3).fold(0, |i, j| if d[j].abs() > d[i].abs() { j } else { i });
        Self::face(b, i, toward)
    }

    fn clip(&self, origin: Vec3, inside: Vec3) -> Self {
        let mut out = Self::empty();
        let mut a = self.p[self.count - 1];
        let mut da = (a - origin).dot(inside);
        for &b in &self.p[..self.count] {
            let db = (b - origin).dot(inside);
            if (da < 0. && db > 0.) || (db < 0. && da > 0.) {
                out.push(a + (b - a) * (da / (da - db)));
            }
            if db >= 0. {
                out.push(b);
            }
            a = b;
            da = db;
        }
        out
    }
}

fn edge(b: Cuboid, i: usize, toward: Vec3) -> [Vec3; 2] {
    let p = b.support(toward);
    let dir = b.frame.axes[i];
    [p, p - dir * (2. * b.half[i].copysign(dir.dot(toward)))]
}

pub(super) fn patch(
    a: Cuboid,
    b: Primitive,
    n: Vec3,
    feature: Feature,
    pad: f32,
    gap: f32,
) -> Patch {
    let (reference, mut incident, normal) = match feature {
        Feature::FaceB(i) => {
            let r = match b {
                Primitive::Box(b) => Polygon::face(b, i, n),
                Primitive::Triangle(t) => Polygon::triangle(t),
            };
            (r, Polygon::incident(a, -n), n)
        }
        Feature::FaceA(i) => {
            let inc = match b {
                Primitive::Box(b) => Polygon::incident(b, n),
                Primitive::Triangle(t) => Polygon::triangle(t),
            };
            (Polygon::face(a, i, -n), inc, -n)
        }
        Feature::Edge(i, j) => {
            let other = match b {
                Primitive::Box(b) => edge(b, j, n),
                Primitive::Triangle(t) => [t.0[j], t.0[(j + 1) % 3]],
            };
            let (p, q) = segment_pair(edge(a, i, -n), other);
            return Patch::single((p + q) * 0.5, gap);
        }
    };
    for i in 0..reference.count {
        let p = reference.p[i];
        let q = reference.p[(i + 1) % reference.count];
        let opposite = reference.p[(i + 2) % reference.count];
        let mut inward = normal.cross(q - p);
        if inward.dot(opposite - p) < 0. {
            inward = -inward;
        }
        incident = incident.clip(p, inward);
        if incident.count == 0 {
            break;
        }
    }
    let mut contacts = [Witness::default(); CLIP_CAPACITY];
    let mut len = 0;
    for &p in &incident.p[..incident.count] {
        let d = (p - reference.p[0]).dot(normal);
        if d <= pad + 1.0e-5 {
            let point = p - normal * (0.5 * d);
            if !contacts[..len]
                .iter()
                .any(|x| x.point.distance_squared(point) < 1.0e-12)
            {
                contacts[len] = Witness { point, gap: d };
                len += 1;
            }
        }
    }
    if len == 0 {
        // A face can collapse to an edge after rounding at the first TOI.
        let p = a.support(-n);
        let q = match b {
            Primitive::Box(b) => b.closest(p),
            Primitive::Triangle(t) => {
                let [x, y, z] = t.0;
                [[x, y], [y, z], [z, x]]
                    .map(|e| segment_pair([p, p], e).1)
                    .into_iter()
                    .min_by(|u, v| u.distance_squared(p).total_cmp(&v.distance_squared(p)))
                    .unwrap()
            }
        };
        return Patch::single((p + q) * 0.5, gap);
    }
    // Prefer the deepest point, then cover the face instead of keeping four
    // consecutive vertices of a long, thin intersection polygon.
    if len > 4 {
        let deepest = (0..len)
            .min_by(|&i, &j| contacts[i].gap.total_cmp(&contacts[j].gap))
            .unwrap();
        contacts.swap(0, deepest);
        for k in 1..4 {
            let score = |i: usize| {
                contacts[..k]
                    .iter()
                    .map(|p| {
                        let d = contacts[i].point - p.point;
                        let tangent = d - n * d.dot(n);
                        tangent.dot(tangent)
                    })
                    .fold(f32::INFINITY, f32::min)
            };
            let next = (k..len)
                .max_by(|&i, &j| score(i).total_cmp(&score(j)))
                .unwrap();
            contacts.swap(k, next);
        }
    }
    Patch {
        points: contacts[..4].try_into().unwrap(),
        count: len.min(4),
    }
}
