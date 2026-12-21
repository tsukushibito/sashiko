//! UV1 varies piecewise linearly on the actual mesh. Store coarse vertices
//! directly and only expand cells with detail or transition triangles.
use super::{Result, TerrainDetail};
use crate::landscape::render::geometry::grain_chart;
use crate::math::Vec3;
use sashiko_renderer::core::graph::ImageDesc;

const EDGE: usize = 9;
const LIMIT: usize = 16384;
const MAX_BYTES: usize = 128 << 20;
const STRIDE: usize = 16;

#[cfg(test)]
mod tests;

pub(super) struct Chart {
    pub desc: ImageDesc,
    pub data: Vec<u8>,
}

impl Chart {
    pub fn build(detail: &TerrainDetail) -> Result<Self> {
        let grid = detail.base().grid();
        Self::region(detail, [0; 2], grid.dimensions().map(|v| v - 1))
    }
    pub(super) fn region(
        detail: &TerrainDetail,
        offset: [usize; 2],
        extent: [usize; 2],
    ) -> Result<Self> {
        let grid = detail.base().grid();
        let [w, h] = extent.map(|v| v + 1);
        let global = |[i, j]: [usize; 2]| [i + offset[0], j + offset[1]];
        if w > LIMIT || h > LIMIT || w * h > MAX_BYTES / STRIDE {
            return Err("ground VT chart exceeds the resident terrain window".into());
        }
        let cells = || (0..h - 1).flat_map(|z| (0..w - 1).map(move |x| [x, z]));
        let count = cells()
            .filter(|&ij| detail.cell(global(ij)).unwrap().1.len() > 2)
            .count();
        // Leave whole blocks below the grid. Very narrow terrains still
        // need enough columns for all of their refined patches.
        let blocks = count.div_ceil(((LIMIT - h) / EDGE).max(1)).max(1);
        let width = w.max(blocks * EDGE);
        let height = h + EDGE * count.div_ceil(width / EDGE);
        if width > LIMIT || height > LIMIT || width * height > MAX_BYTES / STRIDE {
            return Err("ground VT detail chart exceeds budget".into());
        }
        let mut data = vec![0; STRIDE * width * height];
        let mut next = 0;
        for [x, z] in cells() {
            let (tile, faces) = detail.cell(global([x, z])).unwrap();
            let mut store = |i: usize, j: usize, uv: [f32; 2]| {
                let at = STRIDE * (i + j * width);
                data[at..at + 8].copy_from_slice(uv.map(f32::to_le_bytes).as_flattened());
            };
            let origin = grid.world(global([x, z]));
            let end = grid.world(global([x + 1, z + 1]));
            let mut corner = |i: usize, j: usize| {
                let q = grid.world(global([i, j]));
                let p = faces
                    .iter()
                    .flatten()
                    .map(|&v| tile.vertices()[v as usize])
                    .find(|p| [p.x(), p.z()] == q)
                    .ok_or("missing ground chart vertex")?;
                store(i, j, grain_chart(p));
                Ok::<_, &str>(())
            };
            corner(x, z)?;
            if x + 2 == w {
                corner(x + 1, z)?
            }
            if z + 2 == h {
                corner(x, z + 1)?
            }
            if x + 2 == w && z + 2 == h {
                corner(x + 1, z + 1)?
            }
            if faces.len() == 2 {
                continue;
            }
            let ox = next % (width / EDGE) * EDGE;
            let oz = h + next / (width / EDGE) * EDGE;
            next += 1;
            // At a transition, evaluate the chart on the original fan.
            // Only interpolation *between* these points can differ there.
            for j in 0..EDGE {
                for i in 0..EDGE {
                    let q = [i, j];
                    let at = std::array::from_fn(|k| {
                        f64::from(origin[k])
                            + (f64::from(end[k]) - f64::from(origin[k])) * (q[k] as f64 / 8.)
                    });
                    let uv = faces
                        .iter()
                        .find_map(|f| interpolate(f.map(|v| tile.vertices()[v as usize]), at))
                        .ok_or("missing refined ground chart sample")?;
                    store(ox + i, oz + j, uv);
                }
            }
            let at = STRIDE * (x + z * width) + 8;
            data[at..at + 8]
                .copy_from_slice([ox as f32, oz as f32].map(f32::to_le_bytes).as_flattened());
        }
        Ok(Self {
            desc: ImageDesc::rgba32_float(width as u32, height as u32),
            data,
        })
    }
}

fn interpolate([a, b, c]: [Vec3; 3], [x, z]: [f64; 2]) -> Option<[f32; 2]> {
    let [x, z] = [x - f64::from(a.x()), z - f64::from(a.z())];
    let u = b - a;
    let v = c - a;
    let [ux, uz, vx, vz] = [u.x(), u.z(), v.x(), v.z()].map(f64::from);
    let det = uz * vx - ux * vz;
    if det <= 0. {
        return None;
    }
    let s = (z * vx - x * vz) / det;
    let t = (x * uz - z * ux) / det;
    if s < -1e-6 || t < -1e-6 || s + t > 1.000001 {
        return None;
    }
    let [a, b, c] = [a, b, c].map(grain_chart);
    Some(std::array::from_fn(|k| {
        a[k] + (b[k] - a[k]) * s as f32 + (c[k] - a[k]) * t as f32
    }))
}
