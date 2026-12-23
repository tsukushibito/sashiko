//! Plate coordinates wrap once around the trunk and follow arc length in
//! metres. Sample the actual triangulation, including taper and the swell at
//! the roots, so the underside can anchor in the same bed seen in the gaps.
use super::*;
use wood::Ring;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Bed {
    rows: Vec<(f32, Ring)>,
    points: Vec<Vec3>,
    sides: usize,
}

struct Sample {
    p: Vec3,
    n: Vec3,
    du: Vec3,
}

/// Old, overgrown branch bases on the lower stem. A shallow pit is
/// surrounded by an uneven roll of wood. Both the bed and the cracks use
/// the same coordinates, so the scales part around the swelling.
#[derive(Default)]
pub(super) struct Scar {
    pub rise: f32,
    drift: [f32; 2],
}

pub(super) fn scar(id: u64, u: f32, arc: f32) -> Scar {
    let band = (arc / 0.74).floor() as u64;
    if !(1..=5).contains(&band) {
        return Scar::default();
    }
    let tag = seed(id, band as usize + 80);
    let along = arc - (band as f32 + 0.5 + 0.12 * signed(tag, 1)) * 0.74;
    let across = (u - unit(id, 80 + band) + 0.5).rem_euclid(1.) - 0.5;
    let y = along / (0.073 + 0.019 * signed(tag, 2));
    let x = across / (0.026 + 0.007 * signed(tag, 3)) + 0.24 * y;
    let d = (x * x + y * y).sqrt();
    if d >= 2. {
        return Scar::default();
    }
    let r = d * (1. + 0.11 * bark::noise([u, arc], 39, 17));
    let roll = (-4. * (r - 0.87).powi(2)).exp();
    let pit = (-6. * r * r).exp();
    let flow = (1. - d * 0.5).powi(2);
    Scar {
        rise: (0.021 * roll - 0.009 * pit) * (1. - 0.25 * d * d),
        drift: [across * 1.6 * flow, along * 0.52 * flow],
    }
}

impl Bed {
    pub(super) fn add(&mut self, arc: f32, ring: Ring, row: &[Vertex]) {
        self.sides = row.len();
        self.rows.push((arc, ring));
        self.points.extend(row.iter().map(|v| v.position));
    }

    fn sample(&self, u: f32, arc: f32) -> Sample {
        let row = self
            .rows
            .partition_point(|r| r.0 < arc)
            .clamp(1, self.rows.len() - 1)
            - 1;
        let (a, lo) = self.rows[row];
        let (b, hi) = self.rows[row + 1];
        let t = ((arc - a) / (b - a)).clamp(0., 1.);
        let x = u.rem_euclid(1.) * self.sides as f32;
        let i = x as usize % self.sides;
        let j = (i + 1) % self.sides;
        let f = x.fract();
        let point = |r: usize, c: usize| self.points[r * self.sides + c];
        let (p, q, r, s) = (
            point(row, i),
            point(row, j),
            point(row + 1, i),
            point(row + 1, j),
        );
        let p = if f + t <= 1. {
            p + (q - p) * f + (r - p) * t
        } else {
            s + (q - s) * (1. - t) + (r - s) * (1. - f)
        };
        let axis = (hi.p - lo.p) / (b - a);
        let outward = (p - blend(lo.p, hi.p, t)).normalize_or_zero();
        let du = axis.cross(outward).normalize_or_zero();
        let n = (outward + axis * ((lo.r - hi.r) / (b - a))).normalize_or_zero();
        Sample { p, n, du }
    }

    // A broad triangle can cut across a healed branch collar even if
    // all its vertices are clear. Check the two middle strips on the
    // actual bed. Neither the lips nor their buried backs move here.
    fn fit_face(&self, rows: &mut [Vertex], lo: [[f32; 2]; 3], hi: [[f32; 2]; 3]) {
        let site = [lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]];
        let vertex = |i: usize| 3 + i % 3 + (i / 3) * SECTION as usize;
        for tri in [[0, 1, 3], [3, 1, 4], [1, 2, 4], [4, 2, 5]] {
            let [a, b, c] = tri.map(|i| site[i]);
            let bed = self.sample((a[0] + b[0] + c[0]) / 3., (a[1] + b[1] + c[1]) / 3.);
            let [p, q, r] = tri.map(|i| rows[vertex(i)].position);
            // Leave a fraction of a millimetre for the difference between
            // the radial direction and the slope at the root flare.
            let correction = (bed.p - (p + q + r) / 3.).dot(bed.n) + 0.00045;
            if correction > 0. {
                for i in tri {
                    rows[vertex(i)].position += bed.n * correction;
                }
            }
        }
    }

    pub(super) fn grow(&self, model: &mut Model, id: u64) {
        let radius = self.rows.iter().find(|r| r.1.p.y() >= 1.3).unwrap().1.r;
        let columns = (radius * TAU / 0.034).round().clamp(16., 74.) as i32;
        let last = self.rows.last().unwrap().0;
        let lattice = Lattice { columns, id };
        for j in 1..(last / PITCH) as i32 - 1 {
            let (_, ring) = self.rows[self.rows.partition_point(|r| r.0 < j as f32 * PITCH)];
            if ring.r < 0.05 {
                break;
            }
            for i in 0..columns {
                let (center, tag) = lattice.site(i, j);
                let uv = [center.x() / columns as f32, center.y() * PITCH * 0.42];
                let age = (1.22 - ring.p.y() * 0.245
                    + 0.46 * bark::noise(uv, 5, 3)
                    + 0.135 * signed(tag, 5))
                .clamp(0., 1.);
                if unit(tag, 6) > 0.04 + age * 1.29 {
                    continue;
                }
                let cell = lattice.cell(center, i, j);
                let sheet = Plate {
                    tag,
                    age,
                    radius: ring.r,
                    center,
                };
                sheet.grow(self, &lattice, &cell, model.mesh(Surface::OuterBark));
                model.counts.bark_plates += 1;
            }
        }
    }
}

// Unwrap from the buried centre of the back around the lip and across
// five samples on the face. Duplicate only the hidden UV seam. The chart
// retains its handedness even where a corner curls away from the bed.
const SECTION: u32 = 9;
const PITCH: f32 = 0.131;

struct Plate {
    tag: u64,
    age: f32,
    radius: f32,
    center: Vec3,
}
impl Plate {
    fn grow(&self, bed: &Bed, lattice: &Lattice, cell: &[Vec3], mesh: &mut Mesh) {
        let id = self.tag;
        // Neighbouring scales often break away together. Narrow remnants
        // leave wider patches of the finer sheets visible between them.
        let plot = [
            self.center.x() / lattice.columns as f32,
            self.center.y() * PITCH * 0.1,
        ];
        let loss = (1.42 * bark::noise(plot, 8, 27) + 0.27 * signed(id, 14)).clamp(0., 1.);
        let shift = [
            (0.20
                + (self.center.y() * PITCH * 0.096).min(0.17)
                + 0.28 * (1. - self.age)
                + 0.107 * signed(id, 20)
                + 0.28 * loss)
                .min(0.815),
            unit(id, 21),
        ];
        // Most of a scale is still bonded to the stem. Only a short
        // section of one edge separates, leaving the other edge seated.
        let depth =
            (0.00072 + 0.00183 * self.age) * (0.61 + 0.78 * unit(id, 7)) * (1. - 0.26 * loss);
        let lift = (0.00024 + 0.0042 * unit(id, 8).powi(2))
            * (self.radius / 0.17).min(1.)
            * (1. - 0.35 * loss);
        let flap = 0.13 + 0.74 * unit(id, 17);
        let span = 0.17 + 0.26 * unit(id, 18);
        let rim = 0.08 + 0.24 * unit(id, 19);
        let lip = if unit(id, 9) > 0.5 { 1. } else { -1. };
        let length = cell.iter().map(|p| p.y()).fold(0.0_f32, f32::max);
        let base = cell
            .iter()
            .map(|p| p.y())
            .fold(0.0_f32, f32::min)
            .max(0.12 - self.center.y());
        let spacing = 0.0079 + 0.013 * ((self.center.y() * PITCH - 2.15) / 1.9).clamp(0., 1.);
        let steps = ((length - base) * PITCH / spacing).round().clamp(5., 24.) as u32;
        let width = (self.radius * TAU / lattice.columns as f32).min(0.066);
        let wear = 0.008 + 0.103 * (1. - self.age) + 0.31 * unit(id, 11).powi(4) + 0.38 * loss;
        // The bonded shoulder thins into the underlying layers. Let its
        // intersection with the bed trace a broken edge.
        let bite = 0.09 + 0.8 * unit(id, 12);
        let erosion = 0.12 + 0.36 * unit(id, 13);
        let tip = mesh.vertices.len() as u32;
        let start = mesh.indices.len();
        let uv = |x: f32, y: f32| [shift[0] + x / 0.31, shift[1] + y * PITCH / 0.47];
        // Vary how the two ends sink into the bed across the plate.
        let join = |t: f32, s: f32| {
            let end = if t < 0. { 24 } else { 26 };
            let bond = (0.49 + unit(id, end) + 0.61 * s * signed(id, end + 1)).max(0.);
            depth * bond * ((t.abs() - 0.35) / 0.65).max(0.).powi(2)
        };
        // Taper both ends to individual splinters. The tips are outside
        // the last row in UV space as well as in the surface coordinates.
        for sign in [-1_f32, 1.] {
            let y = base + (length - base) * (0.5 + sign * 0.498);
            let [a, b] = interval(cell, y);
            let x = (a + b) * 0.5;
            let [u, arc] = lattice.warp(self.center + Vec3::new(x, y, 0.));
            let p = bed.sample(u, arc);
            mesh.vertices.push(vertex(
                p.p + p.n * (0.17 * depth - join(sign, 0.)),
                p.n.cross(p.du) * sign,
                p.du,
                uv(x * width, y),
                1.,
            ));
        }
        let mut previous = [[0.; 2]; 3];
        for k in 0..=steps {
            let f = k as f32 / steps as f32;
            let y = base + (length - base) * (0.054 + 0.892 * f);
            let [a, b] = interval(cell, y);
            let sid = seed(id, k as usize);
            // One edge of a splinter may be lost before the other. Preserve
            // the shared crack but break up broad transverse cuts at the ends.
            let notch = |n| {
                let fray = (f * 2. - 1.).powi(4) * unit(id, n + if f < 0.5 { 4 } else { 6 });
                let chip = 0.10 * unit(sid, n) + 0.19 * unit(sid, n + 2).powi(7);
                (wear + chip + fray * 0.55).min(0.88) * (b - a) * 0.5
            };
            let left = a + notch(30);
            let right = b - notch(31);
            let curl = lift * (1. - ((f - flap) / span).powi(2)).max(0.).powi(2);
            let ridge = 0.96 + 0.07 * signed(sid, 10);
            let pocket = (1. - ((f - bite) * 3.1).powi(2)).max(0.);
            let sink = depth * (0.075 + erosion * pocket + 0.14 * unit(sid, 12));
            let row = mesh.vertices.len() as u32;
            // A lip and its return share the same point on the stem.
            let section = [-1., -0.73, 0., 0.73, 1.].map(|s| {
                let x = left + (right - left) * (0.5 + s * 0.5);
                let uv = lattice.warp(self.center + Vec3::new(x, y, 0.));
                (s, x, uv, bed.sample(uv[0], uv[1]))
            });
            for (j, i) in [2, 0, 0, 1, 2, 3, 4, 4, 2].into_iter().enumerate() {
                let (s, x, _, ref p) = section[i];
                let flare = (s * lip).max(0.).powi(3) * curl;
                // Fade the attached shoulder into the wood. Both sides
                // of the free lip follow the curl, with a thin cross section.
                let h = if (2..=6).contains(&j) {
                    let edge = if s * lip > 0. { rim } else { -0.06 };
                    let taper = 1. - (1. - edge) * s.powi(4);
                    depth * taper * ridge * (1. - 0.38 * (f * 2. - 1.).powi(8))
                } else {
                    -depth * (0.46 - 0.18 * s * s)
                };
                let h = h + flare - join(2. * f - 1., s) - sink * (s * lip).min(0.).powi(2);
                let texel = match j {
                    0 | 1 => (2. * left - x) * width - depth,
                    7 | 8 => (2. * right - x) * width + depth,
                    _ => x * width,
                };
                mesh.vertices
                    .push(vertex(p.p + p.n * h, p.n, p.du, uv(texel, y), 1.));
            }
            let face = [section[1].2, section[2].2, section[3].2];
            // The two tapered ends intentionally merge into the bed.
            let middle = (k as f32 - 0.5) / steps as f32;
            if (0.19..=0.81).contains(&middle) {
                let start = (row - SECTION) as usize;
                bed.fit_face(&mut mesh.vertices[start..], previous, face);
            }
            previous = face;
            if k == 0 || k == steps {
                for i in 0..SECTION - 1 {
                    let (a, b) = (row + i, row + i + 1);
                    mesh.indices
                        .extend(if k == 0 { [tip, b, a] } else { [tip + 1, a, b] });
                }
            }
            if k > 0 {
                for i in 0..SECTION - 1 {
                    let (a, b) = (row + i, row + i + 1);
                    mesh.indices
                        .extend([a - SECTION, b - SECTION, a, a, b - SECTION, b]);
                }
            }
        }
        shade(
            &mut mesh.vertices[tip as usize..],
            &mesh.indices[start..],
            tip,
        );
    }
}

// A broad face and a paper-thin wall meet at each lip. Weight the normals
// by the corner angle so the wall is not lost to the much larger face.
fn shade(vertices: &mut [Vertex], indices: &[u32], first: u32) {
    let triangles = || {
        indices.as_chunks::<3>().0.iter().map(|tri| {
            tri.map(|i| {
                let j = i - first;
                // Two tips precede the rows. Accumulate the last vertex
                // of each row at the first so the UV seam shades smoothly.
                if j > 2 && (j - 1).is_multiple_of(SECTION) {
                    (j + 1 - SECTION) as usize
                } else {
                    j as usize
                }
            })
        })
    };
    for v in &mut *vertices {
        v.normal = Vec3::ZERO;
    }
    for tri in triangles() {
        let [a, b, c] = tri.map(|i| vertices[i].position);
        let n = (b - a).cross(c - a).normalize_or_zero();
        let sides = [(b - a), (c - b), (a - c)].map(Vec3::normalize_or_zero);
        for k in 0..3 {
            let angle = (-sides[k].dot(sides[(k + 2) % 3])).clamp(-1., 1.).acos();
            vertices[tri[k]].normal += n * angle;
        }
    }
    for v in &mut *vertices {
        v.normal = v.normal.normalize_or_zero();
    }
    // Limit the smoothing across acute folds. Project the three normals
    // toward their common face if their interpolant would point inside.
    // A sharp tip may put two neighbouring faces almost back to back.
    // Reduce the correction there to avoid overshooting on alternate passes.
    for pass in 0..24 {
        let mut adjusted = false;
        let (limit, target) = match pass {
            0..6 => (0.04, 0.18),
            6..18 => (0.04, 0.05),
            _ => (0.006, 0.009),
        };
        for tri in triangles() {
            let [a, b, c] = tri.map(|i| vertices[i].position);
            let n = (b - a).cross(c - a).normalize_or_zero();
            let [u, v, w] = tri.map(|i| vertices[i].normal);
            let alignment = (u + v + w).dot(n) / 3.;
            if alignment < limit {
                let shift = target - alignment;
                for i in tri {
                    vertices[i].normal = (vertices[i].normal + n * shift).normalize_or_zero();
                }
                adjusted = true;
            }
        }
        if !adjusted {
            break;
        }
    }
    for v in &mut vertices[..2] {
        let [x, y, z, _] = v.tangent;
        v.tangent = tangent_frame(v.normal, Vec3::new(x, y, z), 1.);
    }
    for row in vertices[2..].as_chunks_mut::<{ SECTION as usize }>().0 {
        let last = row.len() - 1;
        row[last].normal = row[0].normal;
        for j in 0..last {
            let a = row[(j + last - 1) % last].position;
            let b = row[j].position;
            let c = row[j + 1].position;
            let du = (b - a).normalize_or_zero() + (c - b).normalize_or_zero();
            row[j].tangent = tangent_frame(row[j].normal, du, 1.);
        }
        row[last].tangent = row[0].tangent;
    }
}

fn interval(cell: &[Vec3], y: f32) -> [f32; 2] {
    let mut left = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    let mut p = *cell.last().unwrap();
    for &q in cell {
        if (p.y() > y) != (q.y() > y) {
            let x = p.x() + (q.x() - p.x()) * ((y - p.y()) / (q.y() - p.y()));
            left = left.min(x);
            right = right.max(x);
        }
        p = q;
    }
    [left, right]
}

struct Lattice {
    columns: i32,
    id: u64,
}
impl Lattice {
    fn site(&self, i: i32, j: i32) -> (Vec3, u64) {
        let tag =
            mix(self.id ^ ((i.rem_euclid(self.columns) as u64 + 1) << 32) ^ (j as u32 as u64));
        (
            Vec3::new(
                i as f32 + signed(tag, 1) * 0.44,
                j as f32 + signed(tag, 2) * 0.44,
                0.,
            ),
            tag,
        )
    }

    fn warp(&self, p: Vec3) -> [f32; 2] {
        let arc = p.y() * PITCH;
        let coarse = [p.x() / self.columns as f32, arc * 0.1];
        // Different runs of bark stretch along and around the trunk.
        // Apply the same continuous warp to both sides of every boundary.
        // Fade the vertical displacement at the first ring. Sampling below
        // it would clamp several rows of a scale to the same cross section.
        let stretch = 0.052 * (arc / 0.35).min(1.);
        let uv = [
            coarse[0] + 0.55 * bark::noise(coarse, self.columns / 3, 17) / self.columns as f32,
            arc + stretch * bark::noise(coarse, self.columns / 2, 24),
        ];
        // Share wandering, splintered edges between neighbouring strips.
        let drift = 0.30 * bark::noise(uv, self.columns / 2, 5)
            + 0.092 * bark::noise(uv, self.columns, 22)
            + 0.044 * bark::noise(uv, self.columns, 61);
        let u = uv[0] + drift / self.columns as f32;
        let v = uv[1] + 0.009 * bark::noise(uv, self.columns, 6);
        let bend = scar(self.id, u, v).drift;
        [u + bend[0], v + bend[1]]
    }

    // Clip to the perpendicular bisectors of nearby radial cracks. Keep
    // coordinates local to the site to preserve sub-millimetre gaps.
    fn cell(&self, center: Vec3, x: i32, y: i32) -> Vec<Vec3> {
        let mut cell = vec![
            Vec3::new(-1.5, -1.5, 0.),
            Vec3::new(1.5, -1.5, 0.),
            Vec3::new(1.5, 1.5, 0.),
            Vec3::new(-1.5, 1.5, 0.),
        ];
        let mut next = Vec::with_capacity(12);
        for j in y - 2..=y + 2 {
            for i in x - 2..=x + 2 {
                if i == x && j == y {
                    continue;
                }
                let d = self.site(i, j).0 - center;
                let h = 0.5 * d.dot(d);
                let mut p = *cell.last().unwrap();
                let mut prev = d.dot(p) - h;
                next.clear();
                for &q in &cell {
                    let dist = d.dot(q) - h;
                    if (prev > 0.) != (dist > 0.) {
                        next.push(blend(p, q, prev / (prev - dist)));
                    }
                    if dist <= 0. {
                        next.push(q)
                    }
                    p = q;
                    prev = dist;
                }
                std::mem::swap(&mut cell, &mut next);
            }
        }
        cell
    }
}
