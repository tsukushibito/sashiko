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

    #[inline]
    fn corners(b: Cuboid, i: usize, toward: Vec3) -> [Vec3; 4] {
        let axes = b.frame.axes;
        let c = b.frame.center + axes[i] * b.half[i].copysign(axes[i].dot(toward));
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        let u = axes[j] * b.half[j];
        let v = axes[k] * b.half[k];
        [c - u - v, c + u - v, c + u + v, c - u + v]
    }
    fn face(b: Cuboid, i: usize, toward: Vec3) -> Self {
        let mut face = Self::empty();
        for p in Self::corners(b, i, toward) {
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

    fn clip(&self, origin: Vec3, inside: Vec3, out: &mut Self) {
        out.count = 0;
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
    // An aligned incident face contained in the reference rectangle is
    // already clipped. Keep the same corner order and witness construction.
    if let (Feature::FaceB(i), Primitive::Box(b)) = (feature, b)
        && a.frame.axes == super::geometry::AXES
        && b.frame.axes == super::geometry::AXES
        && let Some(face) = aligned_face(a, b, n, i, pad)
    {
        return face;
    }
    // Clip a common extrusion once in cross-section. Independent polygon
    // intersections at the two ends can otherwise round differently.
    if let Primitive::Box(other) = b {
        let face = match feature {
            Feature::FaceB(i) => prisms(other, i, a, n, pad),
            Feature::FaceA(i) => prisms(a, i, other, -n, pad),
            _ => None,
        };
        if let Some(face) = face {
            return face;
        }
    }
    // A degenerate cross-section is still a segment over the common span.
    let mut p = clipped_patch(a, b, n, feature, pad, gap);
    if p.count == 1
        && let Primitive::Box(b) = b
        && let Some(k) =
            (0..3).find(|&k| n[k] == 0. && a.frame.aligned_on(k) && b.frame.aligned_on(k))
    {
        let lo = (a.frame.center[k] - a.half[k]).max(b.frame.center[k] - b.half[k]);
        let hi = (a.frame.center[k] + a.half[k]).min(b.frame.center[k] + b.half[k]);
        if hi - lo > 1.0e-6 {
            p.points[0].point[k] = lo;
            p.points[1] = p.points[0];
            p.points[1].point[k] = hi;
            p.count = 2;
        }
    }
    p
}

// A face of each prism is a line segment swept along the common axis.
// Intersect the overlapping span and clip the incident segment against
// the two side planes of the reference face, preserving cyclic order.
fn prisms(r: Cuboid, i: usize, o: Cuboid, n: Vec3, pad: f32) -> Option<Patch> {
    let k =
        (0..3).find(|&k| k != i && n[k] == 0. && r.frame.aligned_on(k) && o.frame.aligned_on(k))?;
    let lo = (r.frame.center[k] - r.half[k]).max(o.frame.center[k] - o.half[k]);
    let hi = (r.frame.center[k] + r.half[k]).min(o.frame.center[k] + o.half[k]);
    if hi - lo <= 1.0e-6 {
        return None;
    }
    let tangent = r.frame.axes[3 - i - k];
    let width = r.half[3 - i - k];
    let base = r.frame.center + r.frame.axes[i] * r.half[i].copysign(r.frame.axes[i].dot(n));
    let d = o.frame.local_vector(-n);
    let j = (1..3).fold(0, |i, j| if d[j].abs() > d[i].abs() { j } else { i });
    if j == k {
        return None;
    }
    let c = o.frame.center + o.frame.axes[j] * o.half[j].copysign(d[j]);
    let u = o.frame.axes[3 - j - k] * o.half[3 - j - k];
    let mut a = c - u;
    let mut b = c + u;
    let mut x = (a - base).dot(tangent);
    let mut y = (b - base).dot(tangent);
    if x > y {
        std::mem::swap(&mut x, &mut y);
        std::mem::swap(&mut a, &mut b);
    }
    if x > width || y < -width {
        return None;
    }
    let edge = b - a;
    if x < -width {
        a += edge * ((-width - x) / (y - x));
    }
    if y > width {
        b = b - edge * ((y - width) / (y - x));
    }
    let mut points = [Witness::default(); 4];
    let mut count = 0;
    for p in [a, b] {
        let gap = (p - base).dot(n);
        if gap <= pad + 1e-5 {
            let mut point = p - n * (0.5 * gap);
            point[k] = lo;
            if count > 0 && points[0].point.distance_squared(point) < 1e-12 {
                continue;
            }
            points[count] = Witness { point, gap };
            point[k] = hi;
            points[3 - count] = Witness { point, gap };
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    if count == 1 {
        points[1] = points[3];
    }
    Some(Patch {
        points,
        count: count * 2,
    })
}

#[inline]
pub(super) fn aligned_face(a: Cuboid, b: Cuboid, n: Vec3, i: usize, pad: f32) -> Option<Patch> {
    if (0..3).filter(|&j| j != i).all(|j| {
        let c = a.frame.center[j];
        let h = a.half[j];
        (c + h) - (c - h) > 1.0e-6
            && c - h >= b.frame.center[j] - b.half[j]
            && c + h <= b.frame.center[j] + b.half[j]
    }) {
        let incident = Polygon::corners(a, i, -n);
        let reference = Polygon::corners(b, i, n);
        let d = (incident[0] - reference[0]).dot(n);
        if d <= pad + 1.0e-5 {
            let offset = n * (0.5 * d);
            return Some(Patch {
                points: std::array::from_fn(|j| Witness {
                    point: incident[j] - offset,
                    gap: d,
                }),
                count: 4,
            });
        }
    }
    None
}

fn clipped_patch(a: Cuboid, b: Primitive, n: Vec3, feature: Feature, pad: f32, gap: f32) -> Patch {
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
    // Even a tilted face needs no clipping against an axis-aligned
    // rectangle containing all its vertices. Keep the per-vertex gap
    // and duplicate checks below, including when the patch is an edge.
    let contained = if let (Feature::FaceB(i), Primitive::Box(b)) = (feature, b)
        && b.frame.axes == super::geometry::AXES
    {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        let lo = b.frame.center - b.half;
        let hi = b.frame.center + b.half;
        incident.p[..incident.count]
            .iter()
            .all(|p| p[j] >= lo[j] && p[j] <= hi[j] && p[k] >= lo[k] && p[k] <= hi[k])
    } else {
        false
    };
    // Alternate two workspaces; a pass need only write surviving vertices.
    let mut scratch = Polygon::empty();
    let (mut incident, mut out) = (&mut incident, &mut scratch);
    for i in 0..if contained { 0 } else { reference.count } {
        let p = reference.p[i];
        let q = reference.p[(i + 1) % reference.count];
        let opposite = reference.p[(i + 2) % reference.count];
        let mut inward = normal.cross(q - p);
        if inward.dot(opposite - p) < 0. {
            inward = -inward;
        }
        incident.clip(p, inward, out);
        std::mem::swap(&mut incident, &mut out);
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
        let mut scores = [f32::INFINITY; CLIP_CAPACITY];
        for k in 1..4 {
            let last = contacts[k - 1].point;
            let mut next = k;
            for i in k..len {
                let d = contacts[i].point - last;
                let tangent = d - n * d.dot(n);
                scores[i] = scores[i].min(tangent.dot(tangent));
                if scores[i].total_cmp(&scores[next]).is_ge() {
                    next = i;
                }
            }
            scores.swap(k, next);
            contacts.swap(k, next);
        }
    }
    Patch {
        points: contacts[..4].try_into().unwrap(),
        count: len.min(4),
    }
}
