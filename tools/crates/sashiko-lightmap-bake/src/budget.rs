mod geometry;
mod packing;
mod search;
mod subdivision;
mod target;
pub use target::{ExtraSites, SurfaceCriteria, SurfacePacking, SurfacePlan, SurfaceTargetReport};
mod uv_charts;
mod uv_index;
use crate::{Mesh, Result, transport::kernel};
use glam::{Vec2, Vec3};
use half::f16;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Debug)]
pub struct InsufficientTextureBudget {
    pub requested: usize,
    pub minimum: usize,
}
impl std::fmt::Display for InsufficientTextureBudget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "texture budget {} B is too small; minimum layout requires {} B",
            self.requested, self.minimum
        )
    }
}
impl std::error::Error for InsufficientTextureBudget {}

#[derive(Debug)]
struct CollapsedChart;
impl std::fmt::Display for CollapsedChart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("drawing triangle collapsed at FP32 atlas precision")
    }
}
impl std::error::Error for CollapsedChart {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allocation {
    Adaptive,
    SurfaceArea,
}
#[derive(Clone, Copy)]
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
            allocation: Allocation::SurfaceArea,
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
    /// Interior texel rectangles (x, y, width, height), excluding their packing guards.
    pub chart_rects: Vec<[usize; 4]>,
    /// Row zero corresponds to V=0. Mips are consecutive, largest first.
    pub rgba16f: Vec<[u16; 4]>,
    /// Optional base mip of unreflected static sky/emitter E/pi for the renderer.
    /// Solar and punctual lighting at the receiver are evaluated during drawing.
    pub static_direct: Option<Vec<[f32; 3]>>,
    pub vertices: Vec<DrawVertex>,
    pub faces: Vec<DrawFace>,
    pub device: String,
    pub driver: String,
    /// GPU allocator bytes live during the sampling passes, excluding driver internals.
    pub gpu_workspace_bytes: u64,
    pub measure_time: Duration,
    pub layout_time: Duration,
    pub final_time: Duration,
    pub profile: Option<PageProfile>,
}
/// Wall-clock intervals inside final_time, including parallel worker joins.
#[derive(Default)]
pub struct PageProfile {
    pub index_build: Duration,
    pub indexed_charts: usize,
    pub index_bytes: usize,
    pub triangle_lookup: Duration,
    pub receiver_setup: Duration,
    pub transport: Duration,
    pub accumulate: Duration,
    pub guards_and_encode: Duration,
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
fn extrapolate(outer: Vec3, inner: Vec3, third: Vec3) -> Vec3 {
    // Extrapolate by at most one texel. A minmod slope retains a monotone
    // edge gradient and falls back to a flat extension at a local extremum.
    let (a, b) = (outer - inner, inner - third);
    let slope = a.min(b).max(Vec3::ZERO) + a.max(b).min(Vec3::ZERO);
    (outer + slope).clamp(Vec3::ZERO, Vec3::splat(f16::MAX.to_f32()))
}

fn guard_values(len: usize, at: impl Fn(usize) -> Vec3) -> (Vec3, Vec3) {
    let last = len - 1;
    if len < 3 {
        return (at(0), at(last));
    }
    (
        extrapolate(at(0), at(1), at(2)),
        extrapolate(at(last), at(last - 1), at(last - 2)),
    )
}

fn extend_chart(page: &mut [Vec3], stride: usize, [x, y]: [usize; 2], size: [usize; 2]) {
    let [w, h] = size;
    let footprint = packing::Footprint::new(size);
    let [outer_w, outer_h] = footprint.outer;
    let left = x - footprint.guard;
    let top = y - footprint.guard;
    for row in y..y + h {
        let row = &mut page[row * stride..][left..left + outer_w];
        let start = footprint.guard;
        let end = start + w;
        let (first, last) = guard_values(w, |i| row[start + i]);
        row[..start].fill(first);
        row[end..].fill(last);
    }
    for col in left..left + outer_w {
        let (first, last) = guard_values(h, |i| page[(y + i) * stride + col]);
        for row in top..y {
            page[row * stride + col] = first;
        }
        for row in y + h..top + outer_h {
            page[row * stride + col] = last;
        }
    }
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
    let mut kernel = kernel(meshes, sky, options.samples)?;
    let result = bake_with_kernel(
        meshes,
        options,
        &mut kernel,
        false,
        ReceiverInputs::default(),
    )?;
    kernel.finish()?;
    Ok(result)
}

/// Allocate receiver charts and trace textured scene transport independently of their layout.
pub struct SceneBaker<'a>(
    sashiko_lighting::OpaqueSurfaceKernel,
    Option<&'a sashiko_lighting::BakeScene>,
);

#[derive(Clone, Copy, Default)]
struct ReceiverInputs<'a> {
    normals: &'a [Vec<[[f32; 3]; 3]>],
    uvs: Option<&'a [Vec<[[f32; 2]; 3]>]>,
    world: Option<&'a sashiko_lighting::BakeScene>,
}

impl<'a> SceneBaker<'a> {
    pub fn enable_timing(&mut self) -> Result<()> {
        self.0.enable_timing()
    }

    pub fn take_timing(&mut self) -> Option<sashiko_lighting::DispatchTiming> {
        self.0.take_timing()
    }

    /// Importance-sampled emissive triangles for opaque, untextured diffuse scenes.
    pub fn diffuse(meshes: &[Mesh], sky: [f32; 3], samples: u32) -> Result<Self> {
        Ok(Self(kernel(meshes, sky, samples)?, None))
    }
    pub fn new(
        scene: &'a sashiko_lighting::BakeScene,
        light: sashiko_lighting::Lighting,
        samples: u32,
    ) -> Result<Self> {
        // SAFETY: scene.comp.hlsl shares the packer's guarded table addressing,
        // one workgroup per receiver and two vec4 output records per group.
        Ok(Self(
            unsafe {
                sashiko_lighting::OpaqueSurfaceKernel::from_scene(
                    scene,
                    light,
                    samples,
                    include_bytes!("../shaders/scene.comp.spv"),
                )?
            },
            Some(scene),
        ))
    }
    pub fn bake(&mut self, receivers: &[Mesh], options: BakeOptions) -> Result<BudgetLightmap> {
        if !(1..=4096).contains(&options.samples) {
            return Err("unsupported path count".into());
        }
        bake_with_kernel(
            receivers,
            options,
            &mut self.0,
            true,
            ReceiverInputs {
                world: self.1,
                ..Default::default()
            },
        )
    }
    /// Use connected nonoverlapping input UVs on receivers with subtexel triangles.
    /// Corners are in the same winding and source order as the world triangles.
    pub fn bake_with_attributes(
        &mut self,
        receivers: &[Mesh],
        normals: &[Vec<[[f32; 3]; 3]>],
        uvs: Option<&[Vec<[[f32; 2]; 3]>]>,
        options: BakeOptions,
    ) -> Result<BudgetLightmap> {
        if !(1..=4096).contains(&options.samples)
            || receivers.len() != normals.len()
            || uvs.is_some_and(|u| {
                u.len() != receivers.len()
                    || receivers
                        .iter()
                        .zip(u)
                        .any(|(m, a)| m.triangles.len() != a.len())
            })
            || receivers
                .iter()
                .zip(normals)
                .any(|(m, u)| m.triangles.len() != u.len())
        {
            return Err("invalid textured lightmap receivers".into());
        }
        bake_with_kernel(
            receivers,
            options,
            &mut self.0,
            true,
            ReceiverInputs {
                normals,
                uvs,
                world: self.1,
            },
        )
    }
    pub fn indirect(
        &mut self,
        points: &[crate::SurfaceSample],
        paths: u32,
        seed: u32,
    ) -> Result<Vec<[f32; 3]>> {
        if !(1..=4096).contains(&paths) {
            return Err("unsupported path count".into());
        }
        Ok(search::trace(&mut self.0, points, paths, seed)?
            .into_iter()
            .map(|v| v.to_array())
            .collect())
    }
    pub fn finish(self) -> Result<()> {
        self.0.finish()
    }
}

// Bound both pilot and final receiver batches to the native transport's dispatch capacity.
const RECEIVER_BATCH: usize = 8192;

fn bake_with_kernel(
    meshes: &[Mesh],
    options: BakeOptions,
    kernel: &mut sashiko_lighting::OpaqueSurfaceKernel,
    keep_direct: bool,
    inputs: ReceiverInputs<'_>,
) -> Result<BudgetLightmap> {
    match bake_layout(meshes, options, kernel, false, keep_direct, inputs) {
        Err(e) if e.is::<CollapsedChart>() => {
            bake_layout(meshes, options, kernel, true, keep_direct, inputs)
        }
        other => other,
    }
}

fn bake_layout(
    meshes: &[Mesh],
    options: BakeOptions,
    kernel: &mut sashiko_lighting::OpaqueSurfaceKernel,
    isolate_slivers: bool,
    keep_direct: bool,
    inputs: ReceiverInputs<'_>,
) -> Result<BudgetLightmap> {
    let start = Instant::now();
    let mut charts = if let Some(uvs) = inputs.uvs {
        uv_charts::build(meshes, uvs, isolate_slivers)?
    } else if isolate_slivers {
        geometry::build_charts(meshes, true)?
    } else {
        geometry::charts(meshes)?
    };
    if !inputs.normals.is_empty() {
        for f in charts.iter_mut().flat_map(|c| &mut c.faces) {
            f.source_normals = inputs.normals[f.mesh][f.source].map(Vec3::from);
        }
    }
    let size = packing::page(charts.len(), options.max_texture_bytes)?;
    let mut layout_time = start.elapsed();
    let measure = Instant::now();
    let mut sample =
        |points: &[crate::SurfaceSample], paths, seed| search::trace(kernel, points, paths, seed);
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
        search::refine_layout(&mut charts, &probes, &mut sample, size, options.samples)?
    } else {
        packing::area_layout(&charts, size)
    };
    let origins = packing::pack(&sizes, size).ok_or("selected layout does not fit")?;
    layout_time += layout.elapsed();
    let mut page = trace_page(
        &charts,
        size,
        &sizes,
        &origins,
        None,
        kernel,
        options.samples,
        keep_direct,
        inputs.world,
    )?;
    page.measure_time = measure_time;
    page.layout_time = layout_time;
    Ok(page)
}

#[allow(clippy::too_many_arguments)]
fn trace_page(
    charts: &[geometry::Island],
    size: packing::Size,
    sizes: &[packing::Size],
    origins: &[packing::Size],
    rotations: Option<&[bool]>,
    kernel: &mut sashiko_lighting::OpaqueSurfaceKernel,
    samples: u32,
    keep_direct: bool,
    world: Option<&sashiko_lighting::BakeScene>,
) -> Result<BudgetLightmap> {
    let gpu_workspace_bytes = kernel.allocation_bytes()?;
    let device = kernel.execution().device.clone();
    let driver = kernel.execution().driver.clone();
    let final_start = Instant::now();
    let mut page = vec![Vec3::ZERO; size[0] * size[1]];
    let mut static_direct = keep_direct.then(|| vec![Vec3::ZERO; page.len()]);
    let mut vertices = Vec::new();
    let mut faces = Vec::new();
    let mut vertex_map = HashMap::new();
    // Batch across chart boundaries. Small charts should not each need a GPU fence.
    let mut locations = Vec::with_capacity(RECEIVER_BATCH);
    let mut destinations = Vec::with_capacity(RECEIVER_BATCH);
    let mut points = Vec::with_capacity(RECEIVER_BATCH);
    let mut next_points = Vec::new();
    let mut profile = kernel.timing_enabled().then(PageProfile::default);
    let build_start = profile.as_ref().map(|_| Instant::now());
    let indices: Vec<_> = charts.iter().map(uv_index::UvIndex::new).collect();
    if let (Some(p), Some(start)) = (&mut profile, build_start) {
        p.index_build = start.elapsed();
        p.indexed_charts = indices.iter().flatten().count();
        p.index_bytes = indices.capacity() * size_of::<Option<uv_index::UvIndex>>()
            + indices
                .iter()
                .flatten()
                .map(uv_index::UvIndex::heap_bytes)
                .sum::<usize>();
    }
    let lookup = |id: usize, uv| {
        let chart = &charts[id];
        match &indices[id] {
            Some(index) => index.receiver(chart, uv),
            None => chart.receiver_face(uv),
        }
    };
    let offsets = [
        Vec2::new(0.25, 0.25),
        Vec2::new(0.75, 0.25),
        Vec2::new(0.25, 0.75),
        Vec2::new(0.75, 0.75),
    ];
    let strata = if samples >= 4 { 4 } else { 1 };
    let mut flush = |locations: &mut Vec<(usize, Vec2, Vec2)>,
                     destinations: &mut Vec<usize>|
     -> Result<()> {
        if locations.is_empty() {
            return Ok(());
        }
        let timed = profile.is_some();
        let prepare_layer = |offset: Vec2, output: &mut Vec<crate::SurfaceSample>| {
            use rayon::prelude::*;
            let prepare = |c: &geometry::Island, dims: Vec2, f: &geometry::Face, bary| {
                let mut sample = f.at(bary);
                if let Some(world) = world {
                    let texel_area =
                        c.area / c.projected_area * (c.extent / dims).element_product();
                    sample.position = world.exposed_receiver(
                        sample.position,
                        f.normal.into(),
                        0.25 * texel_area.sqrt(),
                    );
                }
                sample
            };
            if timed {
                // Separate parallel passes only for profiling, avoiding a clock read per receiver.
                let begin = Instant::now();
                let hits: Vec<_> = locations
                    .par_iter()
                    .with_min_len(64)
                    .map(|&(id, cell, dims)| {
                        let (f, bary) = lookup(id, (cell + offset) / dims);
                        (&charts[id], dims, f, bary)
                    })
                    .collect();
                let lookup_time = begin.elapsed();
                let begin = Instant::now();
                hits.into_par_iter()
                    .with_min_len(64)
                    .map(|(c, dims, f, bary)| prepare(c, dims, f, bary))
                    .collect_into_vec(output);
                (lookup_time, begin.elapsed())
            } else {
                locations
                    .par_iter()
                    .with_min_len(64)
                    .map(|&(id, cell, dims)| {
                        let (f, bary) = lookup(id, (cell + offset) / dims);
                        prepare(&charts[id], dims, f, bary)
                    })
                    .collect_into_vec(output);
                (Duration::ZERO, Duration::ZERO)
            }
        };
        let mut trace_layer = |i: usize,
                               input: &[crate::SurfaceSample],
                               profile: &mut Option<PageProfile>|
         -> Result<()> {
            let paths = samples / strata as u32 + u32::from((i as u32) < samples % strata as u32);
            let begin = profile.as_ref().map(|_| Instant::now());
            let values = kernel.sample_with_parameters(input, [paths, 51 + i as u32])?;
            let accumulate = begin.map(|begin| {
                let now = Instant::now();
                profile.as_mut().unwrap().transport += now - begin;
                now
            });
            let weight = paths as f32 / samples as f32;
            for (&dst, [d, b]) in destinations.iter().zip(values) {
                let indirect = Vec3::new(b[0], b[1], b[2]);
                let direct = Vec3::new(d[0], d[1], d[2]);
                if !indirect.is_finite() || !direct.is_finite() {
                    return Err("nonfinite surface light".into());
                }
                page[dst] += indirect * weight;
                if let Some(extra) = static_direct.as_mut() {
                    extra[dst] += direct * weight;
                }
            }
            if let (Some(t), Some(begin)) = (profile, accumulate) {
                t.accumulate += begin.elapsed();
            }
            Ok(())
        };
        let first = if strata == 1 {
            Vec2::splat(0.5)
        } else {
            offsets[0]
        };
        let mut prep_time = prepare_layer(first, &mut points);
        for i in 0..strata {
            if let Some(p) = &mut profile {
                p.triangle_lookup += prep_time.0;
                p.receiver_setup += prep_time.1;
            }
            if i + 1 == strata {
                trace_layer(i, &points, &mut profile)?;
            } else {
                // Stage the next stratum on Rayon. Only the caller touches the
                // Vulkan executor, and the scope joins before either buffer is reused.
                rayon::in_place_scope(|scope| {
                    scope.spawn(|_| prep_time = prepare_layer(offsets[i + 1], &mut next_points));
                    trace_layer(i, &points, &mut profile)
                })?;
                std::mem::swap(&mut points, &mut next_points);
            }
        }
        locations.clear();
        destinations.clear();
        Ok(())
    };
    for (i, ((chart, [w, h]), [x, y])) in charts.iter().zip(sizes).zip(origins).enumerate() {
        let rotated = rotations.is_some_and(|r| r[i]);
        let dims = Vec2::new(*w as f32, *h as f32);
        let origin = Vec2::new(*x as f32, *y as f32);
        let extent = Vec2::new(size[0] as f32, size[1] as f32);
        for f in &chart.faces {
            let uv = f
                .atlas_uv(origin, dims, extent, rotated)
                .ok_or(CollapsedChart)?;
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
                let [dx, dy] = if rotated {
                    [h - 1 - row, col]
                } else {
                    [col, row]
                };
                destinations.push((y + dy) * size[0] + x + dx);
                locations.push((i, Vec2::new(col as f32, row as f32), dims));
                if locations.len() == RECEIVER_BATCH {
                    flush(&mut locations, &mut destinations)?;
                }
            }
        }
    }
    flush(&mut locations, &mut destinations)?;
    let encode_start = profile.as_ref().map(|_| Instant::now());
    let mut chart_rects = Vec::with_capacity(sizes.len());
    for (i, (&origin, &local_size)) in origins.iter().zip(sizes).enumerate() {
        let mut chart_size = local_size;
        if rotations.is_some_and(|r| r[i]) {
            chart_size.swap(0, 1);
        }
        chart_rects.push([origin[0], origin[1], chart_size[0], chart_size[1]]);
        extend_chart(&mut page, size[0], origin, chart_size);
        if let Some(extra) = static_direct.as_mut() {
            extend_chart(extra, size[0], origin, chart_size);
        }
    }
    let rgba16f = mips(page, size)?;
    let static_direct = static_direct.map(|v| v.into_iter().map(|p| p.to_array()).collect());
    if let (Some(t), Some(begin)) = (&mut profile, encode_start) {
        t.guards_and_encode = begin.elapsed();
    }
    Ok(BudgetLightmap {
        size,
        chart_rects,
        rgba16f,
        static_direct,
        vertices,
        faces,
        device,
        driver,
        gpu_workspace_bytes,
        measure_time: Duration::ZERO,
        layout_time: Duration::ZERO,
        final_time: final_start.elapsed(),
        profile,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_continues_consistent_slopes_and_preserves_extrema() {
        let line = [
            Vec3::new(1., 8., 3.),
            Vec3::new(3., 5., 1.),
            Vec3::new(4., 4., 2.),
        ];
        assert_eq!(
            guard_values(line.len(), |i| line[i]),
            (Vec3::new(0., 9., 3.), Vec3::new(5., 3., 2.))
        );
        assert_eq!(guard_values(2, |i| line[i]), (line[0], line[1]));
    }

    #[test]
    fn ordinary_mip_filtering_preserves_each_guarded_chart_at_its_uv_edges() {
        let size = [64, 128];
        let charts = [[17, 35], [10, 13], [1, 5], [16, 32]];
        let origins = packing::pack(&charts, size).unwrap();
        let mut base = vec![Vec3::ZERO; size[0] * size[1]];
        for (i, (&[w, h], &[x, y])) in charts.iter().zip(&origins).enumerate() {
            for row in y..y + h {
                let start = row * size[0] + x;
                base[start..start + w].fill(Vec3::splat((i + 1) as f32));
            }
        }
        for (&dims, &origin) in charts.iter().zip(&origins) {
            extend_chart(&mut base, size[0], origin, dims);
        }
        let chain = mips(base, size).unwrap();
        for (i, (&[w, h], &[x, y])) in charts.iter().zip(&origins).enumerate() {
            let mut offset = 0;
            for lod in 0..=[2, 1, 0, 2][i] {
                let step = 1 << lod;
                let [mw, mh] = size.map(|n| n / step);
                for py in [y, y + h / 2, y + h] {
                    for px in [x, x + w / 2, x + w] {
                        let at = Vec2::new(px as f32, py as f32) / step as f32 - 0.5;
                        // Every tap with nonzero weight must reproduce the chart,
                        // including taps at the exact extremes of its UV domain.
                        for ty in at.y.floor() as usize..=at.y.ceil() as usize {
                            for tx in at.x.floor() as usize..=at.x.ceil() as usize {
                                assert_eq!(
                                    chain[offset + ty * mw + tx],
                                    encode(Vec3::splat((i + 1) as f32)).unwrap()
                                );
                            }
                        }
                    }
                }
                offset += mw * mh;
            }
        }
    }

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
    fn sunlight_bounces_from_textured_lambertian_surface() {
        use sashiko_lighting::{BakeMaterial, BakeScene, Lighting, Sun, Texture, Triangle};
        let material = {
            use sashiko_material::{Channel, Factor, Input, Material, MaterialGraph, texture};
            let mapped = Material::dielectric()
                .base_color(Input::Map {
                    texture: texture("color"),
                    factor: Factor::Value([0.8, 0.6, 0.4]),
                    channel: Channel::R,
                })
                .metallic(Input::Map {
                    texture: texture("orm"),
                    factor: Factor::Value(0.5),
                    channel: Channel::B,
                });
            BakeMaterial::from_template(
                &MaterialGraph::from(mapped).compile().unwrap(),
                vec![Some(0), Some(1)],
            )
            .unwrap()
        };
        let floor = Triangle {
            positions: [
                [-10000., 0., -10000.],
                [0., 0., 10000.],
                [10000., 0., -10000.],
            ],
            uv: [[0.5; 2]; 3],
            uv1: [[0.; 2]; 3],
            material: 0,
        };
        let scene = BakeScene::new(
            vec![floor],
            vec![material],
            vec![
                Texture::new(1, 1, vec![[0.25, 0.5, 1., 1.]]).unwrap(),
                Texture::new(1, 1, vec![[1., 1., 0.4, 1.]]).unwrap(),
            ],
        )
        .unwrap();
        let light = Lighting::uniform_sky([0.; 3])
            .with_sun(Sun::from_lux([0., 1., 0.], [1.; 3], std::f32::consts::PI).unwrap());
        let mut baker = SceneBaker::new(&scene, light, 128).unwrap();
        let rgb = baker
            .indirect(
                &[crate::SurfaceSample {
                    position: [0., 1., 0.],
                    normal: [0., -1., 0.],
                }],
                128,
                37,
            )
            .unwrap()[0];
        for (v, expected) in rgb.into_iter().zip([0.16, 0.24, 0.32]) {
            assert!(
                (v - expected).abs() < 1e-5,
                "measured {rgb:?}, expected channel {expected}"
            );
        }
        baker.finish().unwrap();
    }

    #[test]
    #[ignore = "requires a Vulkan ray-query device"]
    fn masked_blocker_preserves_hdr_sky_and_excludes_receiver_sun() {
        use sashiko_lighting::{BakeMaterial, BakeScene, Lighting, Sun, Texture, Triangle};
        for alpha in [0., 1.] {
            // The blocker is above the receiver and covers its solar ray.
            let mat = {
                use sashiko_material as ir;
                let mut g = ir::MaterialGraph::from(ir::Material {
                    base_color: [0.; 3].into(),
                    emission_nits: [0.; 3].into(),
                    ..Default::default()
                });
                g.coverage.mode = ir::AlphaMode::Mask;
                g.coverage.opacity = ir::texture("mask").channel(ir::Channel::A);
                BakeMaterial::from_template(&g.compile().unwrap(), vec![Some(0)]).unwrap()
            };
            let blocker = Triangle {
                positions: [[-1., 1., -1.], [0., 1., 1.], [1., 1., -1.]],
                uv: [[0.5; 2]; 3],
                uv1: [[0.; 2]; 3],
                material: 0,
            };
            let mut scene = BakeScene::new(
                vec![blocker],
                vec![mat],
                vec![Texture::new(1, 1, vec![[1., 1., 1., alpha]]).unwrap()],
            )
            .unwrap();
            let sky = scene
                .add_sky_map(
                    Texture::new(2, 1, vec![[0.25, 0.5, 1., 1.]; 2]).unwrap(),
                    0.4,
                )
                .unwrap();
            let light = Lighting::environment_map(sky, 2.)
                .with_sun(Sun::from_lux([0., 1., 0.], [1.; 3], std::f32::consts::PI).unwrap());
            let mut baker = SceneBaker::new(&scene, light, 128).unwrap();
            let [d, i] = baker
                .0
                .sample(&[crate::SurfaceSample {
                    position: [0.; 3],
                    normal: [0., 1., 0.],
                }])
                .unwrap()[0];
            assert_eq!(&i[..3], &[0.; 3]);
            if alpha == 0. {
                for (actual, expected) in d[..3].iter().zip([0.5, 1., 2.]) {
                    assert!((actual - expected).abs() < 1e-5);
                }
                let receiver = Mesh {
                    triangles: vec![[[0., 0., 0.], [0., 0., 1.], [1., 0., 0.]]],
                    diffuse: [1.; 3],
                    emission: [0.; 3],
                };
                let page = baker
                    .bake(&[receiver], BakeOptions::new(packing::bytes([16, 16]), 128))
                    .unwrap();
                let [x, y, w, h] = page.chart_rects[0];
                let direct = page.static_direct.unwrap();
                for row in y..y + h {
                    let start = row * page.size[0] + x;
                    assert!(direct[start][2] > 0.);
                    assert_eq!(direct[start - 1], direct[start]);
                    assert_eq!(direct[start + w], direct[start + w - 1]);
                }
            } else {
                assert!(d[2] > 0. && d[2] < 2. && d[0] < 0.5);
            }
            baker.finish().unwrap();
        }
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
