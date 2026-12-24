//! Unwrap the actual fitted sheets once around the bole. The base wood
//! keeps its original pitch, including the extra repeats near the apex.
use super::*;
mod root;
pub use root::{RootChart, RootSample};

#[derive(Default)]
pub struct Chart {
    span: [f32; 2],
    rows: Vec<[f32; 2]>,
    /// Outer cork UV and estimated thickness at the centre of a texel.
    pub plates: Vec<Option<[f32; 3]>>,
    // Authoring only. Shares the stem's arc-length parameterization.
    pub weather: Vec<bark::Weather>,
    pub roots: Vec<RootChart>,
}

impl Chart {
    pub const WIDTH: usize = 512;
    pub const HEIGHT: usize = 2048;

    pub(in super::super) fn begin(
        &mut self,
        ring: &[Vertex],
        rows: impl Iterator<Item = [f32; 2]>,
    ) {
        self.span = [ring[0].uv[0], ring.last().unwrap().uv[0] - ring[0].uv[0]];
        self.rows.extend(rows);
        self.plates.resize(Self::WIDTH * Self::HEIGHT, None);
    }
    fn length(&self) -> f32 {
        self.rows.last().unwrap()[0]
    }
    fn sample(&self, x: f32, axis: usize) -> f32 {
        let i = self
            .rows
            .partition_point(|s| s[axis] < x)
            .clamp(1, self.rows.len() - 1);
        let [a, b] = [self.rows[i - 1], self.rows[i]];
        let t = ((x - a[axis]) / (b[axis] - a[axis])).clamp(0., 1.);
        a[1 - axis] + (b[1 - axis] - a[1 - axis]) * t
    }
    /// Map the camera mesh to the continuous bark unwrap. Two texels of
    /// padding avoid bleeding across the cap and the buried base.
    pub fn uv(&self, [u, v]: [f32; 2]) -> [f32; 2] {
        let s = (u - self.span[0]) / self.span[1];
        let t = self.sample(v, 1) / self.length();
        [
            s,
            (2. + t * (Self::HEIGHT - 4) as f32) / Self::HEIGHT as f32,
        ]
        .map(|x| x.clamp(0., 1.))
    }
    pub fn base(&self, x: usize, y: usize) -> [f32; 2] {
        let u = (x as f32 + 0.5) / Self::WIDTH as f32;
        let arc = self.arc(y);
        [self.span[0] + self.span[1] * u, self.sample(arc, 0)]
    }
    pub(in super::super) fn arc(&self, y: usize) -> f32 {
        (y as f32 - 1.5) * self.length() / (Self::HEIGHT - 4) as f32
    }

    pub(in super::super) fn sheet(
        &mut self,
        slot: Option<usize>,
        mesh: &Mesh,
        first: usize,
        start: usize,
        sites: &[[f32; 2]],
    ) {
        let (w, h, length, plates) = match slot {
            Some(n) => {
                let root = &mut self.roots[n];
                (
                    RootChart::WIDTH,
                    RootChart::HEIGHT,
                    root.length(),
                    &mut root.plates,
                )
            }
            None => (Self::WIDTH, Self::HEIGHT, self.length(), &mut self.plates),
        };
        let span = (h - 4) as f32 / length;
        for face in mesh.indices[start..].as_chunks::<6>().0 {
            let corners = [face[0], face[1], face[2]].map(|k| k as usize);
            // Extra notch vertices at the chipped rim are finer than one
            // texel. Keep the crack open on the coarse surface.
            let ids = corners.map(|i| (i - first) / 2);
            if ids.iter().any(|&i| i >= sites.len()) {
                continue;
            }
            let [a, b, c] = ids.map(|i| {
                let [u, arc] = sites[i];
                Vec3::new(u * w as f32, arc * span + 2., 0.)
            });
            let tex = corners.map(|k| {
                let v = &mesh.vertices[k];
                let d = (v.position - mesh.vertices[k + 1].position).length();
                Vec3::new(v.uv[0], v.uv[1], d)
            });
            let det = (b - a).cross(c - a).z();
            if det.abs() < 1e-5 {
                continue;
            }
            let range = |x: f32, y: f32, z: f32| {
                x.min(y).min(z).floor() as i32..x.max(y).max(z).ceil() as i32
            };
            for y in range(a.y(), b.y(), c.y()) {
                if !(0..h as i32).contains(&y) {
                    continue;
                }
                for x in range(a.x(), b.x(), c.x()) {
                    let p = Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 0.) - a;
                    let s = p.cross(c - a).z() / det;
                    let t = (b - a).cross(p).z() / det;
                    if s >= 0. && t >= 0. && s + t <= 1. {
                        let i = y as usize * w + x.rem_euclid(w as i32) as usize;
                        plates[i] =
                            Some((tex[0] * (1. - s - t) + tex[1] * s + tex[2] * t).to_array());
                    }
                }
            }
        }
    }
}
