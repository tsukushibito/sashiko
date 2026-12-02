mod geometry;
mod packing;
mod search;
use crate::{Mesh, Result, transport::kernel};
use glam::{Vec2, Vec3};
use half::f16;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allocation {
    Adaptive,
    SurfaceArea,
}
pub struct BakeOptions {
    /// Bytes of the resident indirect RGBA16F texture, including every mip.
    pub max_texture_bytes: usize,
    pub samples: u32,
    pub allocation: Allocation,
}
impl BakeOptions {
    pub fn new(max_texture_bytes: usize, samples: u32) -> Self {
        Self {
            max_texture_bytes,
            samples,
            allocation: Allocation::Adaptive,
        }
    }
}
pub struct DrawVertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
}
pub struct DrawFace {
    pub mesh: usize,
    pub source_triangle: usize,
    pub indices: [u32; 3],
    /// Original triangle coordinates for each of the three drawing corners.
    pub barycentric: [[f32; 3]; 3],
}
pub struct BudgetLightmap {
    pub size: [usize; 2],
    /// Row zero corresponds to V=0. Mips are consecutive, largest first.
    pub rgba16f: Vec<[u16; 4]>,
    pub vertices: Vec<DrawVertex>,
    pub faces: Vec<DrawFace>,
    pub device: String,
    pub driver: String,
    /// GPU allocator bytes live during the sampling passes, excluding driver internals.
    pub gpu_workspace_bytes: u64,
    pub measure_time: Duration,
    pub layout_time: Duration,
    pub final_time: Duration,
}
fn encode(v: Vec3) -> Result<[u16; 4]> {
    let c = v.to_array().map(f16::from_f32);
    if !c.iter().all(|x| x.is_finite()) {
        return Err("irradiance outside RGBA16F range".into());
    }
    Ok([
        c[0].to_bits(),
        c[1].to_bits(),
        c[2].to_bits(),
        f16::ONE.to_bits(),
    ])
}
fn mips(mut page: Vec<Vec3>, [mut w, mut h]: [usize; 2]) -> Result<Vec<[u16; 4]>> {
    let mut out = Vec::with_capacity(packing::bytes([w, h]) / 8);
    loop {
        let start = out.len();
        for p in &page {
            out.push(encode(*p)?);
        }
        if w == 1 && h == 1 {
            break;
        }
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        page.clear();
        for y in 0..nh {
            for x in 0..nw {
                let mut sum = Vec3::ZERO;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let p = out[start + (2 * y + dy).min(h - 1) * w + (2 * x + dx).min(w - 1)];
                        sum += Vec3::new(
                            f16::from_bits(p[0]).to_f32(),
                            f16::from_bits(p[1]).to_f32(),
                            f16::from_bits(p[2]).to_f32(),
                        );
                    }
                }
                page.push(sum * 0.25);
            }
        }
        w = nw;
        h = nh;
    }
    Ok(out)
}

/// Bake diffuse indirect E/pi. Placement and UV refinement never affect the ray scene.
pub fn bake(meshes: &[Mesh], sky: [f32; 3], options: BakeOptions) -> Result<BudgetLightmap> {
    let start = Instant::now();
    let mut charts = geometry::charts(meshes)?;
    let size = packing::page(charts.len(), options.max_texture_bytes)?;
    let mut kernel = kernel(meshes, sky, options.samples)?;
    let gpu_workspace_bytes = kernel.allocation_bytes()?;
    let device = kernel.execution().device.clone();
    let driver = kernel.execution().driver.clone();
    let mut layout_time = start.elapsed();
    let measure = Instant::now();
    let mut sample = |points: &[crate::SurfaceSample], paths, seed| {
        search::trace(&mut kernel, points, paths, seed)
    };
    let probes = if options.allocation == Allocation::Adaptive {
        Some(search::Probes::new(
            &charts,
            &mut sample,
            size,
            options.samples,
        )?)
    } else {
        None
    };
    let measure_time = measure.elapsed();
    let layout = Instant::now();
    let sizes = if let Some(probes) = probes {
        let mut fit = search::optimize(&charts, &probes, &mut sample, size, options.samples)?;
        if fit.refine.iter().any(|&s| s) {
            let split = geometry::subdivide(&charts, &fit.refine)?;
            if packing::pack(&vec![[1, 1]; split.len()], size).is_some() {
                let candidate =
                    search::optimize(&split, &probes, &mut sample, size, options.samples)?;
                if candidate.loss < fit.loss {
                    charts = split;
                    fit = candidate;
                }
            }
        }
        fit.sizes
    } else {
        packing::area_layout(&charts, size)
    };
    let origins = packing::pack(&sizes, size).ok_or("selected layout does not fit")?;
    layout_time += layout.elapsed();
    let final_start = Instant::now();
    let mut page = vec![Vec3::ZERO; size[0] * size[1]];
    let mut vertices = Vec::new();
    let mut faces = Vec::new();
    let mut vertex_map = HashMap::new();
    // Batch across chart boundaries. Small charts should not each need a GPU fence.
    let mut locations = Vec::with_capacity(512);
    let mut destinations = Vec::with_capacity(512);
    let offsets = [
        Vec2::new(0.25, 0.25),
        Vec2::new(0.75, 0.25),
        Vec2::new(0.25, 0.75),
        Vec2::new(0.75, 0.75),
    ];
    let strata = if options.samples >= 4 { 4 } else { 1 };
    let mut flush = |locations: &mut Vec<(&geometry::Island, Vec2, Vec2)>,
                     destinations: &mut Vec<usize>|
     -> Result<()> {
        for (i, &offset) in offsets.iter().take(strata).enumerate() {
            let paths = options.samples / strata as u32
                + u32::from((i as u32) < options.samples % strata as u32);
            let offset = if strata == 1 {
                Vec2::splat(0.5)
            } else {
                offset
            };
            let points: Vec<_> = locations
                .iter()
                .map(|(c, cell, dims)| c.receiver((*cell + offset) / *dims))
                .collect();
            let values = search::trace(&mut kernel, &points, paths, 51 + i as u32)?;
            for (&dst, value) in destinations.iter().zip(values) {
                page[dst] += value * (paths as f32 / options.samples as f32);
            }
        }
        locations.clear();
        destinations.clear();
        Ok(())
    };
    for ((chart, [w, h]), [x, y]) in charts.iter().zip(&sizes).zip(&origins) {
        let dims = Vec2::new(*w as f32, *h as f32);
        let origin = Vec2::new(*x as f32, *y as f32);
        let extent = Vec2::new(size[0] as f32, size[1] as f32);
        for f in &chart.faces {
            let uv = f.uv.map(|v| (origin + v * dims) / extent);
            if (uv[1] - uv[0]).perp_dot(uv[2] - uv[0]) <= 0. {
                return Err("drawing triangle collapsed at FP32 atlas precision".into());
            }
            let mut indices = [0; 3];
            for k in 0..3 {
                let position = f.world[k].to_array();
                let texcoord = uv[k].to_array();
                let key = (
                    f.mesh,
                    position.map(f32::to_bits),
                    texcoord.map(f32::to_bits),
                );
                let candidate = u32::try_from(vertices.len())?;
                indices[k] = *vertex_map.entry(key).or_insert_with(|| {
                    vertices.push(DrawVertex {
                        position,
                        uv: texcoord,
                    });
                    candidate
                });
            }
            faces.push(DrawFace {
                mesh: f.mesh,
                source_triangle: f.source,
                indices,
                barycentric: f.bary.map(|v| v.to_array()),
            });
        }
        for row in 0..*h {
            for col in 0..*w {
                destinations.push((y + row) * size[0] + x + col);
                locations.push((chart, Vec2::new(col as f32, row as f32), dims));
                if locations.len() == 512 {
                    flush(&mut locations, &mut destinations)?;
                }
            }
        }
    }
    flush(&mut locations, &mut destinations)?;
    kernel.finish()?;
    for ([x, y], [w, h]) in origins.into_iter().zip(sizes) {
        for row in y..y + h {
            page[row * size[0] + x - 1] = page[row * size[0] + x];
            page[row * size[0] + x + w] = page[row * size[0] + x + w - 1];
        }
        for (src, dst) in [(y, y - 1), (y + h - 1, y + h)] {
            let i = src * size[0] + x - 1;
            page.copy_within(i..i + w + 2, dst * size[0] + x - 1);
        }
    }
    Ok(BudgetLightmap {
        size,
        rgba16f: mips(page, size)?,
        vertices,
        faces,
        device,
        driver,
        gpu_workspace_bytes,
        measure_time,
        layout_time,
        final_time: final_start.elapsed(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rectangular_mips_round_trip_and_reject_overflow() {
        let input = (0..8).map(|i| Vec3::splat(i as f32)).collect();
        let stored = mips(input, [4, 2]).unwrap();
        assert_eq!(stored.len() * 8, packing::bytes([4, 2]));
        assert_eq!(stored[8], encode(Vec3::splat(2.5)).unwrap());
        assert_eq!(stored[9], encode(Vec3::splat(4.5)).unwrap());
        assert_eq!(stored[10], encode(Vec3::splat(3.5)).unwrap());
        assert!(encode(Vec3::splat(70000.)).is_err());
    }

    #[test]
    #[ignore = "requires a Vulkan ray-query device"]
    fn budgeted_plane_bakes_zero_indirect_in_every_mip() {
        let meshes = [Mesh {
            triangles: vec![[[0., 0., 0.], [0., 0., 1.], [1., 0., 0.]]],
            diffuse: [0.5; 3],
            emission: [0.; 3],
        }];
        let options = BakeOptions::new(packing::bytes([8, 8]), 128);
        let result = bake(&meshes, [0.25, 0.5, 1.], options).unwrap();
        assert_eq!(result.size, [8, 8]);
        assert_eq!(result.rgba16f.len() * 8, packing::bytes([8, 8]));
        assert!(
            result
                .rgba16f
                .iter()
                .all(|p| *p == [0, 0, 0, f16::ONE.to_bits()])
        );
        assert_eq!(result.faces.len(), 1);
    }
}
