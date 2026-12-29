//! Intersect placed, rotated stone triangles with the local sloping sheet.
//! Scratch bins disappear after the river vertices have been prepared.
use super::{Vec2, Vec3, smooth, xz};
use crate::terrain::{RockField, RockMesh, RockPose, StreamReach, TerrainDetail, WaterSheet};
use std::cell::OnceCell;

const BIN: f32 = 1.;
const TRAIL: f32 = 2.4;
struct Edge {
    a: Vec2,
    delta: Vec2,
    inverse: f32,
    outward: Vec2,
}
struct Cut {
    edges: Vec<Edge>,
    center: Vec2,
    radius: f32,
}
pub(super) struct Shoals {
    origin: Vec2,
    bins: Vec<Vec<usize>>,
    cuts: Vec<Cut>,
    width: usize,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Reaction {
    pub normal: Vec2,
    pub influence: f32,
    pub pressure: f32,
    pub flank: f32,
    pub wake: f32,
    pub seam: f32,
    pub spray: f32,
}

// A conservative broad phase. A rock can straddle the window edge, so
// fold exterior faces into the border bins instead of clipping them away.
fn stage_limits(sheet: &WaterSheet, origin: Vec2, w: usize, h: usize) -> impl Fn(Vec3) -> [f32; 2] {
    let mut limits = vec![[f32::INFINITY, f32::NEG_INFINITY]; w * h];
    let cell = move |p: Vec2| {
        let c = (p - origin) / BIN;
        [(c.x() as usize).min(w - 1), (c.y() as usize).min(h - 1)]
    };
    for tri in sheet.triangles() {
        // Include a margin for the bed hit's barycentric tolerance.
        let extent = |k: usize| {
            let [a, b, c] = tri.map(|p| p[k]);
            let lo = a.min(b).min(c);
            let hi = a.max(b).max(c);
            let pad = 0.001 + (hi - lo) * 4e-6;
            (lo - pad, hi + pad)
        };
        let [(x0, x1), (lo, hi), (z0, z1)] = [0, 1, 2].map(extent);
        let [i, j] = cell(Vec2::new(x0, z0));
        let [m, n] = cell(Vec2::new(x1, z1));
        for y in j..=n {
            for [min, max] in &mut limits[y * w + i..=y * w + m] {
                *min = (*min).min(lo);
                *max = (*max).max(hi);
            }
        }
    }
    move |p| {
        let [i, j] = cell(xz(p));
        limits[j * w + i]
    }
}

impl Cut {
    fn slice(
        mesh: &RockMesh,
        pose: RockPose,
        limits: &impl Fn(Vec3) -> [f32; 2],
        stage: impl Fn([f32; 2]) -> Option<f32>,
    ) -> Option<Self> {
        // Query the full detail mesh only for vertices on potential cuts.
        let points: Vec<_> = mesh
            .positions
            .iter()
            .map(|&v| {
                let p = pose.point(v);
                (p, limits(p), OnceCell::new())
            })
            .collect();
        let mut edges = Vec::new();
        let mut lo = [f32::INFINITY; 2];
        let mut hi = [f32::NEG_INFINITY; 2];
        for t in &mesh.triangles {
            let face = t.map(|i| &points[i as usize]);
            if face.iter().all(|(p, band, _)| p.y() > band[1])
                || face.iter().all(|(p, band, _)| p.y() < band[0])
            {
                continue;
            }
            // A missing face behind a dry bank must not generate a contour.
            let [Some(a), Some(b), Some(c)] = face.map(|&(p, _, ref height)| {
                let y = *height.get_or_init(|| stage(xz(p).to_array()));
                Some((p, p.y() - y?))
            }) else {
                continue;
            };
            let vertices = [a, b, c];
            let mut line = [Vec2::ZERO; 2];
            let mut n = 0;
            for i in 0..3 {
                let (p, s) = vertices[i];
                let (q, t) = vertices[(i + 1) % 3];
                if (s > 0.) != (t > 0.) {
                    line[n] = xz(p + (q - p) * (s / (s - t)));
                    n += 1;
                }
            }
            if n != 2 {
                continue;
            }
            let delta = line[1] - line[0];
            let sq = delta.dot(delta);
            if sq < 1e-12 {
                continue;
            }
            // Orient by the geometric face, keeping the sides of a split
            // rock distinct even when the source has a concave outline.
            let mut normal = Vec2::new(delta.y(), -delta.x()) / sq.sqrt();
            if normal.dot(xz((b.0 - a.0).cross(c.0 - a.0))) < 0. {
                normal = -normal
            }
            for point in line {
                for i in 0..2 {
                    lo[i] = lo[i].min(point[i]);
                    hi[i] = hi[i].max(point[i]);
                }
            }
            edges.push(Edge {
                a: line[0],
                delta,
                inverse: 1. / sq,
                outward: normal,
            });
        }
        let span = Vec2::from(hi) - Vec2::from(lo);
        let radius = 0.5 * span.length();
        if edges.is_empty() || radius < 0.067 {
            return None;
        }
        Some(Self {
            edges,
            center: (Vec2::from(hi) + Vec2::from(lo)) * 0.5,
            radius,
        })
    }

    fn nearest(&self, p: Vec2) -> (f32, Vec2) {
        let mut best = f32::INFINITY;
        let mut diff = Vec2::ZERO;
        let mut outward = Vec2::ZERO;
        for e in &self.edges {
            let q = p - e.a;
            let delta = q - e.delta * (q.dot(e.delta) * e.inverse).clamp(0., 1.);
            let d = delta.dot(delta);
            if d < best {
                best = d;
                outward = e.outward;
                diff = delta;
            }
        }
        let distance = best.sqrt();
        let sign = if diff.dot(outward) < 0. { -1. } else { 1. };
        let normal = if distance < 1e-5 {
            outward
        } else {
            diff * (sign / distance)
        };
        (sign * distance, normal)
    }

    fn response(&self, p: Vec2, flow: Vec2, r: &mut Reaction) {
        let q = p - self.center;
        let reach = (0.10 + 0.62 * self.radius).min(0.66);
        let d2 = q.dot(q);
        if d2 > (self.radius + TRAIL).powi(2) {
            return;
        }
        let axis = flow.normalize_or_zero();
        let along = q.dot(axis);
        let across = q.dot(Vec2::new(-axis.y(), axis.x()));
        // Nearest point determines the local impact. Downstream, use
        // the projected width of the actual section across the current.
        if along > 0. && across.abs() < self.radius + 0.34 {
            let mut lo = f32::INFINITY;
            let mut hi = f32::NEG_INFINITY;
            let side = Vec2::new(-axis.y(), axis.x());
            for e in &self.edges {
                let z = (e.a - self.center).dot(side);
                let end = z + e.delta.dot(side);
                lo = lo.min(z.min(end));
                hi = hi.max(z.max(end));
            }
            let width = (0.5 * (hi - lo)).max(0.065);
            let u = along / (width * 3.8).clamp(0.6, TRAIL);
            let cross = (across - 0.5 * (lo + hi)) / (width + 0.10 * along);
            let trail = smooth(along / width)
                * (1. - smooth(u))
                * (1. - smooth((cross.abs() - 0.8) / 0.52));
            r.wake = r.wake.max(trail);
            r.seam = r.seam.max(trail * smooth((cross.abs() - 0.28) / 0.49));
        }
        if d2 > (self.radius + reach).powi(2) {
            return;
        }
        let (gap, normal) = self.nearest(p);
        // Continue smoothly a little way under the mesh; the moving
        // intersection can uncover either side of the reference contour.
        let influence = 1. - smooth((gap.max(0.) + (-gap - 0.10).max(0.) * 1.5) / reach);
        if influence <= r.influence {
            return;
        }
        let incidence = -normal.dot(axis);
        let face = incidence.max(0.);
        let side = 1. - incidence.abs();
        r.normal = normal;
        r.influence = influence;
        r.pressure = face * face * influence;
        r.flank = side * influence;
        r.spray =
            face * influence * smooth((gap + 0.025) / 0.08) * (1. - smooth((gap - 0.065) / 0.14));
    }
}

impl Shoals {
    pub(super) fn prepare(
        bounds: StreamReach,
        bed: &TerrainDetail,
        sheet: &WaterSheet,
        field: Option<&RockField>,
    ) -> Self {
        let [w, h] = [0, 1].map(|i| ((bounds.max[i] - bounds.min[i]) / BIN).ceil() as usize + 1);
        let mut map = Self {
            origin: Vec2::from(bounds.min),
            bins: vec![vec![]; w * h],
            cuts: vec![],
            width: w,
        };
        let stage = |p| sheet.visible_height(bed.hit(p)?, 0.);
        let Some(field) = field else { return map };
        let limits = stage_limits(sheet, map.origin, w, h);
        for rock in &field.instances {
            let pose = rock.pose;
            let reach = pose.size.length();
            if reach < 0.13 || bounds.margin(xz(pose.center).to_array()) < -reach - TRAIL {
                continue;
            }
            let mesh = &field.library.prototypes[rock.prototype as usize].lods[0];
            let Some(cut) = Cut::slice(mesh, pose, &limits, stage) else {
                continue;
            };
            let center = cut.center - map.origin;
            let span = cut.radius + TRAIL;
            let region = |v: f32, max: usize| {
                ((v - span) / BIN).floor().max(0.) as usize
                    ..(((v + span) / BIN).ceil().max(0.) as usize + 1).min(max)
            };
            for j in region(center.y(), h) {
                for i in region(center.x(), w) {
                    map.bins[j * w + i].push(map.cuts.len());
                }
            }
            map.cuts.push(cut);
        }
        map
    }
    pub(super) fn sample(&self, p: Vec2, flow: Vec2) -> Reaction {
        let cell = (p - self.origin) / BIN;
        let bin = &self.bins[cell.y() as usize * self.width + cell.x() as usize];
        let mut reaction = Reaction::default();
        for &k in bin {
            self.cuts[k].response(p, flow, &mut reaction)
        }
        reaction
    }
}
