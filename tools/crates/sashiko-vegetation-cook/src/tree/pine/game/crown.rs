//! Project real terminal geometry into a library of small branch sprays.
//! A tip, its parent fork and the whole third-order fan have different
//! footprints. All are rooted on the surviving shaft and rotate with it.
use super::*;
mod section;
use section::{Facet, Pixel};

const CELL: usize = 128;
const SS: usize = 4;
const N: usize = CELL * SS;
const COLUMNS: usize = 8;
const SIDE: usize = CELL * COLUMNS;
const SPRAYS: usize = 32;
const SPRAY_COUNT: usize = 16;

/// The proxy covers the outer needles of one fan. Sample its dense
/// centre and ragged leading edge, without duplicating the woody stem.
pub(super) fn shadow_uv(i: usize) -> [[f32; 2]; 3] {
    let tile = SPRAYS + i * 7 % SPRAY_COUNT;
    [[0.17, 0.17], [0.83, 0.17], [0.5, 0.69]].map(|[u, v]| {
        [
            ((tile % COLUMNS) as f32 + u) / COLUMNS as f32,
            ((tile / COLUMNS) as f32 + v) / COLUMNS as f32,
        ]
    })
}

pub struct Atlas {
    pub side: usize,
    pub pixels: Vec<[u8; 4]>,
    /// Cross-section XY, sky visibility, transmission.
    pub detail: Vec<[u8; 4]>,
    /// Mean growth direction in projection coordinates, and needle fraction.
    pub axes: Vec<[u8; 4]>,
}

struct Frame {
    origin: Vec3,
    axis: Vec3,
    right: Vec3,
    front: Vec3,
    radius: f32,
    length: f32,
}

type Tips<'a> = &'a [(usize, Placement)];

impl Frame {
    fn fit(model: &Model, origin: Vec3, tips: Tips<'_>, roll: f32) -> Self {
        let ends = || {
            tips.iter()
                .map(|&(id, p)| p.point(model.shoots[id].bud) - origin)
        };
        let mean = ends().fold(Vec3::ZERO, |sum, v| sum + v);
        let axis = if mean.dot(mean) > 1e-6 {
            mean.normalize_or_zero()
        } else {
            tips[0].1.axes[2].normalize_or_zero()
        };
        let u = radial(axis, roll);
        let front = u.cross(axis);
        let mut length = 0.01_f32;
        let mut radius = 0.01_f32;
        for delta in ends() {
            length = length.max(delta.dot(axis));
            radius = radius.max(delta.dot(u).abs());
        }
        // Project the crown radius of a single terminal too. The last
        // pairs extend beyond the bud and the lowest ones reach sideways.
        let terminal = tips[0].1.axes[0].length() * model.shoots[tips[0].0].bud.length();
        let needle = (terminal * 0.66).clamp(0.078, 0.124);
        Self {
            origin,
            axis,
            right: u,
            front,
            radius: radius + needle,
            length: length + needle * 0.84,
        }
    }
    fn project(&self, p: Vec3) -> Vec3 {
        let q = p - self.origin;
        let s = N as f32;
        Vec3::new(
            (0.5 + 0.44 * q.dot(self.right) / self.radius) * s,
            (0.90 - 0.84 * q.dot(self.axis) / self.length) * s,
            q.dot(self.front),
        )
    }
    fn card(&self, mesh: &mut Mesh, tile: usize, outline: &[[f32; 2]], fold: bool) {
        let offset = mesh.vertices.len() as u32;
        let base = [(tile % COLUMNS) as f32, (tile / COLUMNS) as f32];
        // Encode the projection basis even on a folded sheet. V runs
        // toward the stem base. The shader constructs the envelope separately.
        let mut emit = |u: f32, v: f32| {
            let f = (u - 0.5) / 0.44;
            let q = (0.90 - v) / 0.84;
            let bend = if fold { 0.39 * f.abs() } else { 0. };
            let width = if tile >= 48 {
                0.86
            } else if fold {
                1.
            } else {
                0.95
            };
            let length = if tile >= 48 { 0.91 } else { 1. };
            let p = self.origin
                + self.axis * (self.length * q * length)
                + (self.right * (f * width) + self.front * bend) * self.radius;
            let n = self.front;
            let uv = [
                (base[0] + u) / COLUMNS as f32,
                (base[1] + v) / COLUMNS as f32,
            ];
            mesh.vertices.push(vertex(p, n, self.right, uv, -1.));
        };
        if fold {
            // Anchor the centre crease along the actual twig, including
            // the foot. A single convex fan could lift the entire texture.
            for u in [0.01, 0.5, 0.99] {
                emit(u, 0.98);
                emit(u, 0.01);
            }
            for i in [offset, offset + 2] {
                mesh.indices.extend([i, i + 1, i + 2, i + 2, i + 1, i + 3]);
            }
            return;
        }
        for &[u, v] in outline {
            emit(u, v);
        }
        for i in 2..outline.len() as u32 {
            mesh.indices.extend([offset, offset + i - 1, offset + i]);
        }
    }
}

fn raster(pixels: &mut [Pixel], [a, b, c]: [Vec3; 3], face: Facet) {
    let e = b - a;
    let f = c - a;
    let det = e.x() * f.y() - e.y() * f.x();
    if det.abs() < 1e-8 {
        return;
    }
    let range = |x: f32, y: f32, z: f32| {
        x.min(y).min(z).ceil() as usize..=(x.max(y).max(z) as usize).min(N - 1)
    };
    for y in range(a.y(), b.y(), c.y()) {
        for x in range(a.x(), b.x(), c.x()) {
            let dx = x as f32 - a.x();
            let dy = y as f32 - a.y();
            let j = (dx * f.y() - dy * f.x()) / det;
            let k = (dy * e.x() - dx * e.y()) / det;
            let depth = a.z() + j * e.z() + k * f.z();
            let dst = &mut pixels[y * N + x];
            if j >= 0. && k >= 0. && j + k <= 1. {
                dst.add(depth, face);
            }
        }
    }
}

fn colour(kind: Surface, [u, v]: [f32; 2]) -> [f32; 3] {
    if kind != Surface::Needle {
        return [109., 72., 41.];
    }
    let c = if v > 0.81 {
        [152., 107., 54.]
    } else {
        [33. + 82. * v, 64. + 89. * v, 37. + 39. * v]
    };
    c.map(|x| x * (0.74 + 0.61 * u))
}

impl Atlas {
    /// A six-plane conservative hull around the covered texels removes
    /// the transparent corners before the shadow receiver and colour passes.
    /// Leave a filtering gutter at the mask edge and include the stem base.
    fn outline(&self, tile: usize) -> Vec<[f32; 2]> {
        const DIRS: [[f32; 2]; 6] = [
            [1., 0.],
            [-1., 0.],
            [0., 1.],
            [0., -1.],
            [1., 0.84],
            [-1., 0.84],
        ];
        let dot = |a: [f32; 2], b: [f32; 2]| a[0] * b[0] + a[1] * b[1];
        let mut support = DIRS.map(|d| dot(d, [0.5, 0.90]));
        let offset = (tile / COLUMNS * SIDE + tile % COLUMNS) * CELL;
        for y in 0..CELL {
            for x in 0..CELL {
                if self.pixels[offset + y * SIDE + x][3] < 95 {
                    continue;
                }
                let uv = [x, y].map(|n| (n as f32 + 0.5) / CELL as f32);
                for (k, d) in DIRS.into_iter().enumerate() {
                    support[k] = support[k].max(dot(d, uv));
                }
            }
        }
        let mut polygon = vec![[0., 1.], [1., 1.], [1., 0.], [0., 0.]];
        for (d, s) in DIRS.into_iter().zip(support) {
            let limit = s + 0.009 * (d[0].abs() + d[1].abs());
            let mut prev = *polygon.last().unwrap();
            let mut clipped = Vec::new();
            for p in polygon {
                let a = dot(prev, d) - limit;
                let b = dot(p, d) - limit;
                if (a > 0.) != (b > 0.) {
                    clipped.push(std::array::from_fn(|i| {
                        prev[i] + (p[i] - prev[i]) * a / (a - b)
                    }));
                }
                if b <= 0. {
                    clipped.push(p);
                }
                prev = p;
            }
            polygon = clipped;
        }
        polygon
    }

    fn bake(&mut self, model: &Model, tile: usize, frame: &Frame, tips: Tips<'_>, first: usize) {
        let mut pixels = vec![Pixel::EMPTY; N * N];
        let mut stem = |start: Vec3, end: Vec3, stem: f32| {
            let a = frame.project(start);
            let b = frame.project(end);
            let side = Vec3::new(b.y() - a.y(), a.x() - b.x(), 0.).normalize_or_zero() * stem;
            let tip = side * 0.54;
            raster(&mut pixels, [a - side, a + side, b - tip], Facet::WOOD);
            raster(&mut pixels, [b - tip, a + side, b + tip], Facet::WOOD);
        };
        // Recreate the fork hierarchy. Connecting every terminal to the
        // base would fabricate an opaque, brown sail between the needles.
        let mut parent = frame.origin;
        let mut twig = frame.origin;
        for (i, &(_, p)) in tips.iter().enumerate() {
            let t = &model.topology;
            if tips.len() > 5
                && let Ok(j) = t.fans.binary_search_by_key(&(first + i), |g| g.start)
            {
                parent = t.fans[j].origin;
                stem(frame.origin, parent, 3.25);
            }
            if tips.len() > 5
                && let Ok(j) = t.sprays.binary_search_by_key(&(first + i), |g| g.start)
            {
                twig = t.sprays[j].origin;
                stem(parent, twig, 1.95);
            }
            if tips.len() > 1 {
                stem(twig, p.base, if tips.len() > 5 { 0.74 } else { 5.65 });
            }
        }
        let mut first_needle = 1;
        for &(id, p) in tips {
            for part in &model.shoots[id].parts {
                let m = &part.mesh;
                let points: Vec<_> = m
                    .vertices
                    .iter()
                    .map(|v| frame.project(p.point(v.position)))
                    .collect();
                for &face in m.indices.as_chunks::<3>().0 {
                    let indices = face.map(|i| i as usize);
                    let rgb = colour(part.surface, m.vertices[indices[0]].uv);
                    let facet = if part.surface == Surface::Needle {
                        // shoot::needle emits contiguous 13-vertex sections.
                        let id = first_needle + indices[0] / 13;
                        let [a, b, c] = indices.map(|i| p.point(m.vertices[i].position));
                        let [x, y, z, _] = m.vertices[indices[0]].tangent;
                        let dir = p.axes[0] * x + p.axes[1] * y + p.axes[2] * z;
                        Facet::needle(frame, id, rgb, dir, (b - a).cross(c - a))
                    } else {
                        Facet::wood(rgb)
                    };
                    raster(&mut pixels, indices.map(|i| points[i]), facet);
                }
                if part.surface == Surface::Needle {
                    first_needle += m.vertices.len() / 13;
                }
            }
        }
        for y in 2..CELL - 2 {
            for x in 2..CELL - 2 {
                let pixel = (y + tile / COLUMNS * CELL) * SIDE + x + tile % COLUMNS * CELL;
                if let Some([rgba, detail, axes]) = section::resolve(&pixels, frame, x, y) {
                    self.pixels[pixel] = rgba;
                    self.detail[pixel] = detail;
                    self.axes[pixel] = axes;
                }
            }
        }
    }
}

use sashiko_vegetation::model::relief::Shoot as CrownShoot;

// For a convex cross section the mean width over azimuth is perimeter / pi.
// Integrate the actual bent, tapered, instanced triangles. Do not infer
// thickness from the density of a folded card or its alpha cutoff.
fn measure(shoot: &Shoot, placement: Placement, base: Vec3) -> CrownShoot {
    let mut arc = 0.;
    let mut old = 0;
    let mut live = 0.;
    let mut lo = f32::INFINITY;
    let mut hi = 0_f32;
    let mut area = 0.;
    for part in &shoot.parts {
        if part.surface != Surface::Needle {
            continue;
        }
        for vertices in part.mesh.vertices.as_chunks::<13>().0 {
            let p: [Vec3; 13] =
                std::array::from_fn(|i| placement.point(vertices[i].position) - placement.base);
            let shade = vertices[0].uv[1];
            if shade > 0.81 {
                old += 1;
            } else {
                live += shade;
            }
            let mut length = 0.;
            let mut last = Vec3::ZERO;
            for ring in 0..=4 {
                let j = ring * 3;
                let center = if ring == 4 {
                    p[12]
                } else {
                    (p[j] + p[j + 1] + p[j + 2]) / 3.
                };
                if ring != 0 {
                    length += (center - last).length();
                    for edge in 0..3 {
                        let next = (edge + 1) % 3;
                        let a = p[j - 3 + edge];
                        let b = p[j - 3 + next];
                        let c = p[(j + edge).min(12)];
                        let d = p[(j + next).min(12)];
                        area +=
                            0.5 * ((b - a).cross(c - a).length() + (d - c).cross(b - c).length());
                    }
                }
                last = center;
            }
            arc += length;
            lo = lo.min(length);
            hi = hi.max(length);
        }
    }
    let count = 2 * shoot.pairs;
    let mean = arc / count as f32;
    let dir = placement.point(shoot.bud) - placement.base;
    let up = placement.axes[1].normalize_or_zero();
    CrownShoot {
        base: [base.x(), base.y(), base.z(), mean],
        bud: [dir.x(), dir.y(), dir.z(), shoot.pairs as f32],
        variation: [
            old as f32 / count as f32,
            live / (count - old).max(1) as f32,
            lo / mean,
            hi / mean,
        ],
        up: [up.x(), up.y(), up.z(), area / std::f32::consts::PI],
    }
}

pub(super) fn build(
    model: &Model,
    axes: &[shafts::Axes; 3],
) -> ([Mesh; 3], Atlas, Vec<CrownShoot>) {
    let mut shoots = Vec::with_capacity(model.topology.tips.len());
    let mut atlas = Atlas {
        side: SIDE,
        pixels: vec![[59, 85, 46, 0]; SIDE * SIDE],
        detail: vec![[128, 128, 255, 0]; SIDE * SIDE],
        axes: vec![[128, 128, 128, 0]; SIDE * SIDE],
    };
    let mut meshes = <[Mesh; 3]>::default();
    let t = &model.topology;
    for (level, (start, count, groups)) in [
        (0, SPRAYS, None),
        (SPRAYS, SPRAY_COUNT, Some(&t.sprays)),
        (SPRAYS + SPRAY_COUNT, 16, Some(&t.boughs)),
    ]
    .into_iter()
    .enumerate()
    {
        let size = groups.map_or(t.tips.len(), Vec::len);
        let group = |i: usize| match groups {
            Some(g) => (
                g[i].origin,
                &t.tips[g[i].start..g.get(i + 1).map_or(t.tips.len(), |next| next.start)],
                g[i].start,
            ),
            None => (t.tips[i].1.base, &t.tips[i..=i], i),
        };
        for k in 0..count {
            let (base, tips, first) = group((2 * k + 1) * size / (2 * count));
            let frame = Frame::fit(model, base, tips, k as f32 * 2.4);
            atlas.bake(model, start + k, &frame, tips, first);
        }
        let borders: Vec<_> = (start..start + count).map(|k| atlas.outline(k)).collect();
        for i in 0..size {
            let (base, tips, _) = group(i);
            let parent = match groups {
                Some(g) => g[i].parent,
                None => Some(t.tip_stems[i]),
            };
            let base = axes[level].attach(parent, base);
            if level == 0 {
                let (id, p) = tips[0];
                shoots.push(measure(&model.shoots[id], p, base));
            }
            let roll = unit(i as u64, 132) * TAU;
            // The axial leader and side shoots overlap. Give them different
            // rolls and reduce whole forks together at the next mesh level.
            let count_planes = if level == 0 { 2 } else { 1 };
            for j in 0..count_planes {
                let frame = Frame::fit(model, base, tips, roll + 1.43 * j as f32);
                let tile = start + mix((i * 2 + j) as u64) as usize % count;
                frame.card(&mut meshes[level], tile, &borders[tile - start], level == 0);
            }
        }
    }
    (meshes, atlas, shoots)
}
