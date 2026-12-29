use super::*;
use crate::HydrologyMap;
use std::collections::BTreeSet;

/// A sparse subset of the bed's faces. River heights are absolute. A basin
/// sheet uses heights relative to its current free surface, so filling and
/// drying require only a vertical translation, never a mesh upload.
#[derive(Default, Debug)]
pub struct WaterSheet {
    pub(super) faces: Vec<(u32, [Vec3; 3])>,
}

impl WaterSheet {
    pub fn triangles(&self) -> impl ExactSizeIterator<Item = [Vec3; 3]> + '_ {
        self.faces.iter().map(|f| f.1)
    }

    /// Index in `triangles()` for a hit on this sheet's detailed bed.
    /// Reuse only within this terrain generation, e.g. for a refined current.
    pub fn triangle_index(&self, hit: DetailHit) -> Option<usize> {
        self.faces.binary_search_by_key(&hit.key, |f| f.0).ok()
    }

    /// Return only exposed water. Pass zero for a river and the simulated
    /// level for a basin. A dry lip and the ground beneath it cannot ripple.
    pub fn visible_height(&self, hit: DetailHit, level: f32) -> Option<f32> {
        self.height(hit, level)
            .filter(|&y| y > hit.ground.elevation)
    }

    /// Free surface continued under the adjoining bank, for calculating
    /// vertical capillary reach. Never use a buried value as a contact.
    pub fn height(&self, hit: DetailHit, level: f32) -> Option<f32> {
        let i = self.triangle_index(hit)?;
        let [a, b, c] = self.faces[i].1.map(Vec3::y);
        let y = level + a + (b - a) * hit.bc[0] + (c - a) * hit.bc[1];
        Some(y)
    }
}

impl TerrainDetail {
    fn visit(&self, cell: [usize; 2], mut f: impl FnMut(u32, [Vec3; 3])) {
        let (tile, faces) = self.cell(cell).unwrap();
        for (idx, face) in faces.iter().enumerate() {
            f(
                self.face_key(cell, idx),
                face.map(|k| tile.points[k as usize]),
            );
        }
    }

    /// Continue the channel's free surface under the adjacent dry vertices.
    /// Intersect it with the refined bed, keeping identical XZ faces for
    /// rendering, rain and water-depth checks.
    pub fn river(&self) -> WaterSheet {
        self.river_sheet(|_, _, _| {})
    }
    pub(super) fn river_sheet(
        &self,
        mut visit: impl FnMut([usize; 2], [Vec3; 3], [Vec3; 3]),
    ) -> WaterSheet {
        let g = self.base.grid();
        let [w, h] = g.dimensions();
        let mut sheet = WaterSheet::default();
        let level = |p| {
            let s = self.base.vertex(p);
            (s.river_depth > 0.).then_some(s.elevation + s.river_depth)
        };
        for j in 0..h - 1 {
            for i in 0..w - 1 {
                let corners = [[i, j], [i + 1, j], [i, j + 1], [i + 1, j + 1]];
                let wet = corners.map(level);
                if wet.iter().all(Option::is_none) {
                    continue;
                }
                let y: [f32; 4] = std::array::from_fn(|k| {
                    wet[k].unwrap_or_else(|| {
                        let [x, z] = corners[k];
                        let mut sum = 0.;
                        let mut count = 0.;
                        for b in z.saturating_sub(1)..=(z + 1).min(h - 1) {
                            for a in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                                if let Some(v) = level([a, b]) {
                                    sum += v;
                                    count += 1.;
                                }
                            }
                        }
                        sum / count
                    })
                });
                let [x0, z0] = g.world([i, j]);
                let [x1, z1] = g.world([i + 1, j + 1]);
                self.visit([i, j], |key, face| {
                    let points = face.map(|p| {
                        let u = (p.x() - x0) / (x1 - x0);
                        let v = (p.z() - z0) / (z1 - z0);
                        let weights = [(1. - u) * (1. - v), u * (1. - v), (1. - u) * v, u * v];
                        let mut surface = (0..4).map(|k| y[k] * weights[k]).sum::<f32>();
                        if !(0..4).any(|k| weights[k] > 0. && wet[k].is_some()) {
                            surface = surface.min(p.y() - 0.003);
                        }
                        Vec3::new(p.x(), surface, p.z())
                    });
                    if (0..3).any(|k| points[k].y() > face[k].y()) {
                        visit([i, j], face, points);
                        sheet.faces.push((key, points));
                    }
                });
            }
        }
        sheet
    }

    /// Flood connected detailed vertices from a drainage-cell centre up
    /// to the spill level. Separate low spots in the same 2 m footprint
    /// do not automatically acquire a reflecting surface.
    pub fn basin(&self, map: &HydrologyMap, seed: usize) -> Result<WaterSheet, &'static str> {
        let g = self.base.grid();
        if g != map.grid() {
            return Err("basin grid mismatch");
        }
        let cell = map.cells().get(seed).ok_or("unknown basin sample")?;
        let id = cell.basin.ok_or("sample is not a basin")?;
        let stride = usize::from(map.stride());
        let [w, h] = map.dimensions();
        let (mut lo, mut hi) = ([w, h], [0, 0]);
        for (k, s) in map.cells().iter().enumerate() {
            if s.basin == Some(id) {
                for (axis, v) in [k % w, k / w].into_iter().enumerate() {
                    lo[axis] = lo[axis].min(v.saturating_sub(1));
                    hi[axis] = hi[axis].max(v + 2);
                }
            }
        }
        let near = |p| {
            let k = map.index(p).unwrap();
            let (x, z) = (k % w, k / w);
            (z.saturating_sub(1)..=(z + 1).min(h - 1)).any(|j| {
                (x.saturating_sub(1)..=(x + 1).min(w - 1))
                    .any(|i| map.cells()[j * w + i].basin == Some(id))
            })
        };
        let key = |p: Vec3| [p.x().to_bits(), p.z().to_bits()];
        let [sx, sz] = map.center(seed);
        let mut best = f32::INFINITY;
        let mut start = None;
        let mut candidates = Vec::new();
        let mut adjacency = BTreeMap::<_, Vec<usize>>::new();
        for j in lo[1] * stride..hi[1].min(h) * stride {
            for i in lo[0] * stride..hi[0].min(w) * stride {
                self.visit([i, j], |index, face| {
                    let wet = face.map(|p| {
                        p.y() <= cell.spill_m
                            && near([p.x(), p.z()])
                            && self.base.query([p.x(), p.z()]).unwrap().river_depth <= 0.
                    });
                    if !wet.contains(&true) {
                        return;
                    }
                    for (&p, &ok) in face.iter().zip(&wet) {
                        if !ok {
                            continue;
                        }
                        adjacency.entry(key(p)).or_default().push(candidates.len());
                        let d = (p.x() - sx).powi(2) + (p.z() - sz).powi(2);
                        if d < best {
                            best = d;
                            start = Some(key(p));
                        }
                    }
                    candidates.push((index, face, wet));
                });
            }
        }
        let mut stack: Vec<_> = start.into_iter().collect();
        let mut reached = BTreeSet::new();
        while let Some(k) = stack.pop() {
            if !reached.insert(k) {
                continue;
            }
            for &i in &adjacency[&k] {
                let (_, face, wet) = candidates[i];
                for (&p, &ok) in face.iter().zip(&wet) {
                    if ok && !reached.contains(&key(p)) {
                        stack.push(key(p));
                    }
                }
            }
        }
        let mut sheet = WaterSheet::default();
        for (index, face, _) in candidates {
            if !face.iter().any(|&v| reached.contains(&key(v))) {
                continue;
            }
            sheet.faces.push((
                index,
                face.map(|p| {
                    let y = if reached.contains(&key(p)) {
                        0.
                    } else {
                        (p.y() - cell.spill_m - 0.003).min(0.)
                    };
                    Vec3::new(p.x(), y, p.z())
                }),
            ));
        }
        Ok(sheet)
    }
}
