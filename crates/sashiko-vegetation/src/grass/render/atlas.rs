//! Read-only, texel-addressed inputs for the native meadow kernels.
//! All offsets are element counts, kept in the exactly representable f32 range.
use super::super::{
    blade::Part,
    package::{DIVISIONS, Prototype},
};
use crate::Vec3;

pub const PITCH: usize = 2048;
const MAX: usize = 1 << 24;
#[derive(Default)]
pub struct Table(Vec<[f32; 4]>);
pub struct Image {
    pub height: u32,
    pub bytes: Vec<u8>,
}
fn row(p: Vec3, w: f32) -> [f32; 4] {
    [p.x(), p.y(), p.z(), w]
}
impl Table {
    pub fn stands() -> Self {
        Self(vec![[0.; 4]; 12])
    }
    pub fn ground(origin: [f32; 2], spacing: f32, cells: [usize; 2]) -> Self {
        let mut v = vec![[0.; 4]; 2 + cells[0] * cells[1]];
        v[0] = [origin[0], origin[1], spacing, cells[0] as f32];
        v[1][0] = cells[1] as f32;
        Self(v)
    }
    pub fn triangles(&mut self, cell: usize, faces: impl Iterator<Item = [Vec3; 3]>) {
        let first = self.0.len();
        self.0.extend(faces.flatten().map(|v| row(v, 0.)));
        self.0[2 + cell] = [first as f32, ((self.0.len() - first) / 3) as f32, 0., 0.];
    }
    pub fn begin_field(&mut self) {
        self.0[1][1] = self.0.len() as f32;
    }
    pub fn placement(
        &mut self,
        center: Vec3,
        kind: Option<usize>,
        turn: usize,
        sites: [[u8; 3]; 16],
    ) {
        self.0
            .push(row(center, kind.map_or(-1., |k| (k * 8 + turn) as f32)));
        for group in sites.as_chunks::<4>().0 {
            self.0
                .push(group.map(|[k, fill, h]| {
                    f32::from(k) + 4. * f32::from(fill) + 1024. * f32::from(h)
                }));
        }
    }
    /// Return the longest strip per draw bin. Trimming the index grid at
    /// this ring only removes triangles collapsed at the tip for every
    /// blade in the bin. Empty bins keep a valid one-segment template.
    pub fn add(&mut self, slot: usize, p: &Prototype<'_>) -> Result<[usize; 8], &'static str> {
        let mut lengths = [1; 8];
        if slot >= 3 {
            return Err("only three meadow materials are supported");
        }
        let base = self.0.len();
        let profile = p.profile;
        let side = profile.side;
        self.0[4 * slot] = [side as f32, profile.flex, base as f32, 0.];
        self.0[4 * slot + 1].copy_from_slice(&profile.ends[..4]);
        self.0[4 * slot + 2].copy_from_slice(&profile.fade[..4]);
        self.0[4 * slot + 3] = [profile.ends[4], profile.fade[4], 0., 0.];
        self.0.resize(base + side * side * 26, [0.; 4]);
        let axes = self.0.len();
        for a in &p.axes {
            let kind = match a.part {
                Part::Culm => 0.,
                Part::Leaf => 1.,
                Part::Stem => 2.,
                Part::Silk => 3.,
            };
            self.0.extend([
                row(a.curve[0], kind),
                row(a.curve[1], a.fold),
                row(a.curve[2], a.twist),
                row(a.side, f32::from(a.tile)),
                row(a.root, a.ambient),
                [
                    a.damage,
                    (a.seed >> 40) as f32,
                    a.stiffness,
                    (a.plant >> 40) as f32,
                ],
            ]);
        }
        let mut cursor = base;
        for (l, cells) in p.lod.iter().enumerate() {
            let div = DIVISIONS[l];
            let width = side * div;
            let center = |i: usize| (i as f32 + 0.5) / div as f32 - side as f32 * 0.5;
            for (i, c) in cells.iter().enumerate() {
                let start = self.0.len();
                let ranges = if l < 3 {
                    // A visible cell contributes to a small set of grid shapes.
                    // Contiguous ranges let the budget pass count them without
                    // visiting individual blades. Keep a stable, spatially mixed
                    // prefix if an exceptionally dense plot exhausts its quota.
                    let mut by_shape: [Vec<_>; 6] = Default::default();
                    for s in &c.strips {
                        let a = &p.axes[s.axis as usize];
                        let shape = match (a.part, l) {
                            (Part::Culm | Part::Stem, _) => 2,
                            (Part::Silk, 0) => 3,
                            (Part::Leaf, 0) => usize::from(s.grid.0 > 8),
                            _ => 3 + l,
                        };
                        lengths[shape] = lengths[shape].max(s.grid.0);
                        by_shape[shape].push(s);
                    }
                    let n = by_shape.iter().filter(|b| !b.is_empty()).count();
                    self.0.resize(start + n, [0.; 4]);
                    let mut at = start;
                    for (shape, mut batch) in by_shape.into_iter().enumerate() {
                        if batch.is_empty() {
                            continue;
                        }
                        batch.sort_unstable_by_key(|s| p.axes[s.axis as usize].seed);
                        self.0[at] = [self.0.len() as f32, batch.len() as f32, shape as f32, 0.];
                        at += 1;
                        self.0.extend(batch.iter().map(|s| {
                            [
                                (axes + 6 * s.axis as usize) as f32,
                                s.grid.0 as f32,
                                s.width,
                                s.grid.1 as f32,
                            ]
                        }));
                    }
                    n
                } else {
                    let (quads, tail) = c.vertices.as_chunks::<4>();
                    if !tail.is_empty() || quads.len() * 6 != c.faces.len() {
                        return Err("invalid meadow card");
                    }
                    self.0.resize(start + quads.len(), [0.; 4]);
                    for (j, verts) in quads.iter().enumerate() {
                        self.0[start + j] = [self.0.len() as f32, 1., 0., 0.];
                        let f =
                            |a: usize, b: usize| f32::from_le_bytes(verts[a].as_chunks::<4>().0[b]);
                        for (k, t) in [f(0, 10), f(0, 11), f(3, 10), f(3, 11)]
                            .into_iter()
                            .enumerate()
                        {
                            self.0.push([f(k, 0), f(k, 1), f(k, 2), t]);
                        }
                        self.0.push([f(0, 3), f(0, 4), f(0, 5), 0.]);
                        self.0.push([0.; 4]);
                    }
                    quads.len()
                };
                self.0[cursor] = [
                    start as f32,
                    ranges as f32,
                    if l < 3 { center(i % width) } else { 0. },
                    if l < 3 { center(i / width) } else { 0. },
                ];
                cursor += 1;
            }
        }
        if self.0.len() > MAX {
            return Err("grass prototype table exceeds capacity");
        }
        Ok(lengths)
    }
    pub fn finish(self) -> Result<Image, &'static str> {
        if self.0.is_empty() || self.0.len() > MAX {
            return Err("grass record table exceeds capacity");
        }
        let height = self.0.len().div_ceil(PITCH);
        let size = height * PITCH * 16;
        let mut bytes = Vec::with_capacity(size);
        for r in self.0 {
            bytes.extend_from_slice(r.map(f32::to_le_bytes).as_flattened());
        }
        bytes.resize(size, 0);
        Ok(Image {
            height: height as u32,
            bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_is_exact_at_the_maximum_field_density() {
        let mut t = Table::ground([-1., -1.], 2., [1, 1]);
        t.triangles(0, [[Vec3::ZERO, Vec3::Z, Vec3::X]].into_iter());
        t.begin_field();
        t.placement(Vec3::ZERO, Some(2), 3, [[2, 255, 255]; 16]);
        t.placement(Vec3::X, None, 0, [[0; 3]; 16]);
        let first = t.0[1][1] as usize;
        assert_eq!(first, 6);
        assert_eq!(t.0[first][3] as usize, 19);
        assert_eq!(t.0[first + 5][3], -1.);
        for &word in t.0[first + 1..first + 5].as_flattened() {
            let value = word as u32;
            assert_eq!(
                [value & 3, (value >> 2) & 255, (value >> 10) & 255],
                [2, 255, 255]
            );
        }
        let img = t.finish().unwrap();
        assert_eq!(img.height, 1);
        assert_eq!(img.bytes.len(), PITCH * 16);
    }
}
