use crate::{BakeError, BakeScene, Lighting, ProbeShOrder, Vec3};
use rayon::prelude::*;
use sashiko_renderer::pbr::BakedLighting;
use std::{
    collections::HashMap,
    f32::consts::{PI, TAU},
};

mod allocation;
mod refinement;
mod validation;
pub use allocation::ProbeBudget;

/// Controls placement and diffuse irradiance integration for a probe volume.
#[derive(Clone, Copy)]
pub struct ProbeSettings {
    pub backend: crate::BakeBackend,
    /// Highest spherical harmonic degree retained at each probe, across all scenarios.
    pub sh_order: ProbeShOrder,
    /// Smallest desired spacing near geometry. The root also covers an empty margin.
    pub spacing: f32,
    pub max_depth: u8,
    pub rays_per_probe: u32,
}

/// An adaptive probe volume with its transport already selected and prepared.
/// Execution uses the same device that supplied the provenance.
pub struct ProbeBake<'a, const N: usize> {
    scene: &'a BakeScene,
    lights: [Lighting; N],
    settings: ProbeSettings,
    execution: crate::BakeExecution,
    #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
    gpu: Option<crate::gpu::Transport<N>>,
}
impl<const N: usize> ProbeBake<'_, N> {
    pub fn execution(&self) -> &crate::BakeExecution {
        &self.execution
    }
    pub fn bake(self) -> Result<BakedLighting, Box<dyn std::error::Error>> {
        self.scene
            .integrate_probe_volume(self, &[], None)
            .map(|v| v.0)
    }
    /// Prioritize directly probe-lit surfaces when refining and placing captures.
    /// The mask follows the material order supplied to BakeScene::new.
    pub fn bake_with_receiver_materials(
        self,
        mask: &[bool],
    ) -> Result<BakedLighting, Box<dyn std::error::Error>> {
        if mask.len() != self.scene.materials.len() {
            return Err(BakeError("probe receiver mask must match bake materials").into());
        }
        self.scene
            .integrate_probe_volume(self, mask, None)
            .map(|v| v.0)
    }
    /// Allocate octree splits and the supplied ordered reflection gains under shared byte caps.
    pub fn bake_budgeted(
        self,
        mask: &[bool],
        budget: ProbeBudget,
        gains: &[f64],
    ) -> Result<(BakedLighting, usize), Box<dyn std::error::Error>> {
        if mask.len() != self.scene.materials.len()
            || gains.is_empty()
            || gains.iter().any(|g| !g.is_finite() || *g < 0.)
        {
            return Err(BakeError("invalid joint probe inputs").into());
        }
        self.scene
            .integrate_probe_volume(self, mask, Some((budget, gains)))
    }
}
impl Default for ProbeSettings {
    fn default() -> Self {
        Self {
            backend: Default::default(),
            sh_order: ProbeShOrder::L1,
            spacing: 2.,
            max_depth: 5,
            rays_per_probe: 128,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd)]
struct Cell {
    origin: [u32; 3],
    span: u32,
}
fn corner(i: usize) -> [u32; 3] {
    std::array::from_fn(|axis| ((i >> axis) & 1) as u32)
}
fn coords(base: [u32; 3], span: u32, i: usize) -> [u32; 3] {
    let c = corner(i);
    std::array::from_fn(|a| base[a] + span * c[a])
}

pub(super) fn probe_ray(index: u32, count: u32) -> Vec3 {
    let z = 1. - 2. * (index as f32 + 0.5) / count as f32;
    let r = (1. - z * z).max(0.).sqrt();
    let (s, c) = (TAU * (index.reverse_bits() as f64 / 4294967296.) as f32).sin_cos();
    [r * c, z, r * s]
}

// Cartesian weights for the cosine-convolved real SH projection of one ray.
fn linear_sh([x, y, z]: Vec3) -> [f32; 4] {
    [1., 2. * x, 2. * y, 2. * z]
}

fn quadratic_sh(dir: Vec3) -> [f32; 9] {
    let [x, y, z] = dir;
    let [dc, lx, ly, lz] = linear_sh(dir);
    // The five additional terms sum to (5/8) * (3 * dot(dir, normal)^2 - 1)
    // when evaluated against xy, yz, xz, x²-y² and 3z²-1 of the unit normal.
    [
        dc,
        lx,
        ly,
        lz,
        3.75 * x * y,
        3.75 * y * z,
        3.75 * x * z,
        0.9375 * (x * x - y * y),
        0.3125 * (3. * z * z - 1.),
    ]
}

impl BakeScene {
    fn project_probe<const K: usize>(
        &self,
        position: Vec3,
        lights: &[Lighting],
        samples: u32,
        coefficients: &mut [[f32; 4]],
        basis: impl Fn(Vec3) -> [f32; K],
    ) {
        let sample_weight = PI / samples as f32;
        let (scenarios, _) = coefficients.as_chunks_mut::<K>();
        for (&light, dst) in lights.iter().zip(scenarios) {
            let table = self.sky_table(light);
            for j in 0..samples {
                let (dir, weight) = match table {
                    Some((table, yaw)) => {
                        crate::sky_sampling::mixture_ray(table, yaw, None, j, samples)
                    }
                    None => (probe_ray(j, samples), 1.),
                };
                let weights = basis(dir);
                let mut seed = j;
                let radiance = self
                    .incoming(position, dir, light, &mut seed)
                    .map(|l| l * weight);
                for (coefficient, weight) in dst.iter_mut().zip(weights) {
                    for (channel, l) in radiance.into_iter().enumerate() {
                        coefficient[channel] += l * sample_weight * weight;
                    }
                }
            }
        }
    }

    /// Offline comparison at supplied world-space probe positions. Uses uniform sphere quadrature
    /// independently of the production HDR importance sampler.
    /// Evaluate RGB irradiance with [1, x, y, z, xy, yz, xz, x²-y², 3z²-1] for
    /// a unit surface normal (x,y,z). The result already includes the cosine integral.
    /// Optional ray output contains little-endian f32 triples in this order:
    /// all world-space directions, then incident RGB radiance at each position
    /// in input order and, within each position, the same direction order.
    pub fn probe_sh_reference(
        &self,
        positions: &[Vec3],
        light: crate::Lighting,
        samples: u32,
        mut ray_output: Option<&mut dyn std::io::Write>,
    ) -> Result<Vec<[Vec3; 9]>, Box<dyn std::error::Error>> {
        light.validate(self)?;
        if samples == 0 || positions.iter().any(|&p| !crate::finite(p)) {
            return Err(BakeError("invalid probe reference position or sample count").into());
        }
        fn write_triple(output: &mut dyn std::io::Write, v: Vec3) -> std::io::Result<()> {
            for component in v {
                output.write_all(&component.to_le_bytes())?;
            }
            Ok(())
        }
        let capture = ray_output.is_some();
        if let Some(output) = &mut ray_output {
            for j in 0..samples {
                write_triple(*output, probe_ray(j, samples))?;
            }
        }
        let workers = std::thread::available_parallelism().map_or(1, usize::from);
        // With a dump, keep at most 16 MiB of pending ray data or one probe.
        let batch_size = if capture {
            (16 * 1024 * 1024 / size_of::<Vec3>() / samples as usize).max(1)
        } else {
            positions.len().max(1)
        };
        let mut result = vec![[[0.; 3]; 9]; positions.len()];
        for (batch, out) in positions
            .chunks(batch_size)
            .zip(result.chunks_mut(batch_size))
        {
            let chunk = batch.len().div_ceil(workers);
            std::thread::scope(|scope| -> Result<(), Box<dyn std::error::Error>> {
                let mut jobs = Vec::new();
                for (positions, coefficients) in batch.chunks(chunk).zip(out.chunks_mut(chunk)) {
                    jobs.push(scope.spawn(move || {
                        let mut radiances = Vec::new();
                        if capture {
                            radiances.try_reserve_exact(positions.len() * samples as usize)?;
                        }
                        for (&position, sh) in positions.iter().zip(coefficients) {
                            for j in 0..samples {
                                let dir = probe_ray(j, samples);
                                let mut seed = j;
                                let radiance = self.incoming(position, dir, light, &mut seed);
                                if capture {
                                    radiances.push(radiance);
                                }
                                let basis = quadratic_sh(dir);
                                for (coefficient, weight) in sh.iter_mut().zip(basis) {
                                    for (channel, l) in radiance.into_iter().enumerate() {
                                        coefficient[channel] += l * (PI / samples as f32) * weight;
                                    }
                                }
                            }
                        }
                        Ok::<_, std::collections::TryReserveError>(radiances)
                    }));
                }
                for job in jobs {
                    let radiances = job.join().expect("probe worker panicked")?;
                    if let Some(output) = &mut ray_output {
                        for v in radiances {
                            write_triple(*output, v)?;
                        }
                    }
                }
                Ok(())
            })?;
        }
        Ok(result)
    }

    fn intersects_geometry(&self, p: Vec3, size: f32) -> bool {
        let mut i = 0;
        while let Some(node) = self.bvh.0.get(i) {
            if (0..3).any(|a| node.lo[a] > p[a] + size || node.hi[a] < p[a]) {
                i = node.escape as usize;
            } else if node.count > 0 {
                return true;
            } else {
                i += 1;
            }
        }
        false
    }

    /// Use signed first hits on six axes to move a probe off a nearby wall.
    /// Deeply buried probes are excluded; they cannot be relocated within
    /// their local interpolation cell.
    fn place_probe(&self, p: Vec3, cell: f32, receivers: &[bool]) -> (Vec3, bool) {
        let clearance = cell * 0.06;
        let mut backfaces = 0;
        let mut nearest_back = None;
        let mut nearest_front = None;
        let mut receiver_site: Option<(f32, Vec3)> = None;
        for axis in 0..3 {
            for sign in [-1., 1.] {
                let mut d = [0.; 3];
                d[axis] = sign;
                if let Some((hit, material)) = self.trace_probe_surface(p, d, f32::INFINITY) {
                    if receivers.get(material).copied().unwrap_or(false)
                        && hit.distance <= 0.35 * cell
                        && receiver_site.is_none_or(|(distance, _)| hit.distance < distance)
                    {
                        // Stand off along the actual face normal, including for
                        // grazing foliage, and keep the capture on its incident side.
                        let offset = std::array::from_fn(|a| {
                            hit.distance * d[a] + 0.02 * cell * hit.normal[a]
                        });
                        let travel = crate::dot(offset, offset).sqrt();
                        if travel <= 0.35 * cell
                            && (travel == 0.
                                || self.trace(p, offset.map(|v| v / travel), travel).is_none())
                        {
                            receiver_site = Some((hit.distance, offset));
                        }
                    }
                    let candidate = if hit.backface {
                        backfaces += 1;
                        &mut nearest_back
                    } else {
                        &mut nearest_front
                    };
                    if candidate
                        .as_ref()
                        .is_none_or(|(dist, _)| hit.distance < *dist)
                    {
                        *candidate = Some((hit.distance, d));
                    }
                }
            }
        }
        let (distance, direction) = if backfaces >= 4 {
            let (d, ray) = nearest_back.expect("backface hits counted");
            if d + clearance > cell * 0.35 {
                return ([0.; 3], false);
            }
            (d + clearance, ray)
        } else if let Some((_, offset)) = receiver_site {
            return (offset, true);
        } else if let Some((d, ray)) = nearest_front {
            // Capture the incident field on the air side of the nearest surface.
            // Fade the attraction to zero outside the local support and limit
            // displacement to the same fraction used for buried probes.
            let stand_off = 0.02 * cell;
            let toward = (d - stand_off)
                .min((0.75 * cell - d).max(0.))
                .min(0.35 * cell);
            (toward, ray)
        } else {
            return ([0.; 3], true);
        };
        (direction.map(|v| v * distance), true)
    }
    /// Bake equally spaced lighting scenarios into one atlas. All corners shared by adjacent
    /// leaves are integrated once, including corners at different resolutions.
    pub fn bake_probes<const N: usize>(
        &self,
        scenarios: impl crate::LightingScenarios<N>,
        settings: ProbeSettings,
    ) -> Result<BakedLighting, Box<dyn std::error::Error>> {
        self.prepare_probe_bake(scenarios, settings)?.bake()
    }

    pub fn prepare_probe_bake<const N: usize>(
        &self,
        scenarios: impl crate::LightingScenarios<N>,
        settings: ProbeSettings,
    ) -> Result<ProbeBake<'_, N>, Box<dyn std::error::Error>> {
        let lights = self.lighting(scenarios)?;
        if !settings.spacing.is_normal()
            || settings.spacing <= 0.
            || settings.max_depth as usize > BakedLighting::MAX_DEPTH
            || settings.rays_per_probe == 0
        {
            return Err(BakeError("invalid probe bake settings").into());
        }
        #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
        let gpu = crate::gpu::Transport::prepare(
            settings.backend,
            self,
            lights,
            settings.rays_per_probe,
            settings.sh_order,
        )?;
        #[cfg(not(any(feature = "vulkan", all(windows, feature = "d3d12"))))]
        if !matches!(
            settings.backend,
            crate::BakeBackend::Auto | crate::BakeBackend::Cpu
        ) {
            return Err("requested GPU backend is not compiled".into());
        }
        #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
        let execution = gpu
            .as_ref()
            .map(|transport| transport.execution.clone())
            .unwrap_or_else(crate::BakeExecution::cpu);
        #[cfg(not(any(feature = "vulkan", all(windows, feature = "d3d12"))))]
        let execution = crate::BakeExecution::cpu();
        Ok(ProbeBake {
            scene: self,
            lights,
            settings,
            execution,
            #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
            gpu,
        })
    }
    fn integrate_probe_volume<const N: usize>(
        &self,
        prepared: ProbeBake<'_, N>,
        receivers: &[bool],
        budget: Option<(ProbeBudget, &[f64])>,
    ) -> Result<(BakedLighting, usize), Box<dyn std::error::Error>> {
        let lights = prepared.lights;
        let settings = prepared.settings;
        let bounds = self.bvh.0.first();
        let lo = bounds.map_or([0.; 3], |n| n.lo);
        let hi = bounds.map_or([0.; 3], |n| n.hi);
        let length = (0..3).map(|i| hi[i] - lo[i]).fold(0f32, f32::max) + 2. * settings.spacing;
        let origin: Vec3 = std::array::from_fn(|i| lo[i] + ((hi[i] - lo[i]) - length) * 0.5);
        if !length.is_finite() || !crate::finite(origin) {
            return Err(BakeError("unrepresentable bake bounds").into());
        }
        let divisions = 1u32 << settings.max_depth;
        let scale = length / divisions as f32;
        let position = |key: [u32; 3]| std::array::from_fn(|a| origin[a] + scale * key[a] as f32);
        let mut cells = vec![Cell {
            origin: [0; 3],
            span: divisions,
        }];
        let mut records = Vec::new();
        let mut positions = Vec::new();
        let mut ids = HashMap::new();
        let mut spacings = Vec::new();
        let stride = 2 + settings.sh_order.coefficient_count() * N;
        let start = std::time::Instant::now();
        let allocation = budget
            .map(|(budget, gains)| {
                allocation::plan(
                    self, &lights, settings, receivers, origin, length, budget, gains,
                )
            })
            .transpose()?;
        let planned = std::time::Instant::now();
        let mut first = 0;
        while first < cells.len() {
            let end = cells.len();
            let mut splits = vec![false; end - first];
            crate::reflections::parallel_fill(&mut splits, 16, |offset| {
                let cell = cells[first + offset];
                if let Some((splits, _)) = &allocation {
                    return splits.contains(&cell);
                }
                let size = cell.span as f32 * scale;
                let lo = position(cell.origin);
                cell.span > 1
                    && size > settings.spacing
                    && self.intersects_geometry(lo, size)
                    && (size > 8. * settings.spacing.max(scale)
                        || self.probe_cell_needs_detail(
                            lo,
                            size,
                            &lights,
                            receivers,
                            cell.span == 2 || size * 0.5 <= settings.spacing,
                            settings.sh_order,
                        ))
            });
            for (index, split) in (first..end).zip(splits) {
                let cell = cells[index];
                let size = cell.span as f32 * scale;
                let mut node = [[0.; 4]; 3];
                if split {
                    node[0][0] = cells.len() as f32;
                    let span = cell.span / 2;
                    cells.extend((0..8).map(|i| Cell {
                        origin: coords(cell.origin, span, i),
                        span,
                    }));
                } else {
                    for i in 0..8 {
                        let key = coords(cell.origin, cell.span, i);
                        let id = ids.entry(key).or_insert_with(|| {
                            positions.push(position(key));
                            spacings.push(size);
                            positions.len() - 1
                        });
                        spacings[*id] = spacings[*id].min(size);
                        node[1 + i / 4][i % 4] = *id as f32;
                    }
                }
                if 2 + N.max(2) + cells.len() * 3 + positions.len() * stride > 256 * 16384 {
                    return Err(BakeError(
                        "probe atlas exceeds capacity; increase spacing or reduce depth",
                    )
                    .into());
                }
                records.extend(node);
            }
            first = end;
        }
        let mut texels = vec![
            [origin[0], origin[1], origin[2], length],
            [
                records.len() as f32 / 3.,
                positions.len() as f32,
                0.,
                settings.sh_order.atlas_tag(N),
            ],
        ];
        for i in 0..N.max(2) {
            let sky = self.mean_sky(lights[i.min(N - 1)]);
            texels.push([PI * sky[0], PI * sky[1], PI * sky[2], 0.]);
        }
        texels.extend(records);
        let laid_out = std::time::Instant::now();
        let offsets = positions
            .par_iter_mut()
            .zip(spacings)
            .with_min_len(32)
            .map(|(p, span)| {
                let (delta, valid) = self.place_probe(*p, span, receivers);
                *p = std::array::from_fn(|i| p[i] + delta[i]);
                (delta, valid)
            })
            .collect::<Vec<_>>();
        let relocated = std::time::Instant::now();
        let probe_start = texels.len();
        #[cfg(any(feature = "vulkan", all(windows, feature = "d3d12")))]
        let gpu_result = if let Some(mut gpu) = prepared.gpu {
            let jobs = positions
                .iter()
                .map(|&position| crate::SurfaceSample {
                    position,
                    normal: [0.; 3],
                })
                .collect::<Vec<_>>();
            let result = gpu.trace(&jobs, length)?;
            gpu.finish()?;
            Some(result)
        } else {
            None
        };
        #[cfg(not(any(feature = "vulkan", all(windows, feature = "d3d12"))))]
        let gpu_result: Option<Vec<[f32; 4]>> = None;
        if let Some(result) = gpu_result {
            texels.extend(result);
        } else {
            // Independent receiver work, with fixed per-probe summation order.
            let start = texels.len();
            texels.resize(start + positions.len() * stride, [0.; 4]);
            let threads = std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(positions.len());
            let chunk = positions.len().div_ceil(threads);
            std::thread::scope(|scope| {
                for (receivers, out) in positions
                    .chunks(chunk)
                    .zip(texels[start..].chunks_mut(chunk * stride))
                {
                    scope.spawn(move || {
                        for (&p, data) in receivers.iter().zip(out.chunks_exact_mut(stride)) {
                            for axis in 0..3 {
                                for (side, sign) in [(0, -1.), (1, 1.)] {
                                    let mut d = [0.; 3];
                                    d[axis] = sign;
                                    data[side][axis] =
                                        self.trace(p, d, length).map_or(length, |h| h.distance);
                                }
                            }
                            let coefficients = &mut data[2..];
                            match settings.sh_order {
                                ProbeShOrder::L1 => self.project_probe(
                                    p,
                                    &lights,
                                    settings.rays_per_probe,
                                    coefficients,
                                    linear_sh,
                                ),
                                ProbeShOrder::L2 => self.project_probe(
                                    p,
                                    &lights,
                                    settings.rays_per_probe,
                                    coefficients,
                                    quadratic_sh,
                                ),
                            }
                        }
                    });
                }
            });
        }
        let integrated = std::time::Instant::now();
        for ((offset, valid), p) in offsets
            .into_iter()
            .zip(texels[probe_start..].chunks_exact_mut(stride))
        {
            p[0][3] = f32::from(valid);
            for i in 0..3 {
                p[2 + i][3] = offset[i];
            }
        }
        let bytes = texels
            .into_iter()
            .flatten()
            .flat_map(f32::to_le_bytes)
            .collect();
        let lighting = BakedLighting::from_texels(bytes)
            .map_err(|_| BakeError("invalid computed probe atlas"))?;
        if budget.is_some() {
            eprintln!(
                "Grid spacing {:.3} m ({} probes): allocation {:.3}s, layout {:.3}s, relocation {:.3}s, transport/readback {:.3}s, packing {:.3}s",
                settings.spacing,
                positions.len(),
                (planned - start).as_secs_f64(),
                (laid_out - planned).as_secs_f64(),
                (relocated - laid_out).as_secs_f64(),
                (integrated - relocated).as_secs_f64(),
                integrated.elapsed().as_secs_f64()
            );
        }
        Ok((lighting, allocation.map_or(0, |a| a.1)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdr_probe_projection_resolves_a_small_rotated_sky_patch() {
        let mut pixels = vec![[0.1; 4]; 64 * 32];
        pixels[9 * 64 + 37] = [600., 300., 150., 1.];
        let mut scene = BakeScene::new(vec![], vec![], vec![]).unwrap();
        let sky = scene
            .add_sky_map(crate::Texture::new(64, 32, pixels).unwrap(), 0.4)
            .unwrap();
        let light = Lighting::environment_map(sky, 1.);
        let reference = scene
            .probe_sh_reference(&[[0.; 3]], light, 65536, None)
            .unwrap();
        let mut coefficients = [[0.; 4]; 9];
        scene.project_probe([0.; 3], &[light], 256, &mut coefficients, quadratic_sh);
        for (measured, expected) in coefficients.iter().zip(reference[0]) {
            for c in 0..3 {
                let tolerance = 0.025 * reference[0][0][c];
                assert!(
                    (measured[c] - expected[c]).abs() < tolerance,
                    "channel {c}: {} vs {} (tolerance {tolerance})",
                    measured[c],
                    expected[c]
                );
            }
        }
    }

    #[test]
    fn nearby_capture_stays_on_the_air_side_and_far_capture_stays_on_grid() {
        let scene = BakeScene::new(
            vec![crate::Triangle {
                positions: [[-2., 0., -2.], [0., 0., 2.], [2., 0., -2.]],
                uv: [[0.; 2]; 3],
                uv1: [[0.; 2]; 3],
                material: 0,
            }],
            vec![crate::Material::default()],
            vec![],
        )
        .unwrap();
        for y in [0.001, 0.01, 0.15, 0.4, 0.8] {
            let ([x, dy, z], valid) = scene.place_probe([0., y, 0.], 1., &[]);
            assert!(valid && x == 0. && z == 0.);
            assert!(y + dy >= 0.01999 && dy.abs() <= 0.35);
            if y <= 0.15 {
                assert!((y + dy - 0.02).abs() < 1e-6);
            } else if y == 0.8 {
                assert_eq!(dy, 0.);
            }
        }
    }

    #[test]
    fn capture_near_a_sloped_probe_receiver_keeps_normal_clearance() {
        let triangle = crate::Triangle {
            positions: [[-2., -2., -2.], [0., 0., 2.], [2., 2., -2.]],
            uv: [[0.; 2]; 3],
            uv1: [[0.; 2]; 3],
            material: 0,
        };
        let normal = crate::unit(triangle.normal()).unwrap();
        let scene = BakeScene::new(vec![triangle], vec![Default::default()], vec![]).unwrap();
        let p = [0., 0.1, 0.];
        let (offset, valid) = scene.place_probe(p, 1., &[true]);
        let placed = std::array::from_fn(|a| p[a] + offset[a]);
        assert!(valid);
        assert!((crate::dot(placed, normal) - 0.02).abs() < 1e-6);
    }

    #[test]
    fn quadratic_sky_recovers_analytic_irradiance_and_retains_l1_coefficients() {
        // For sky radiance 1 + dot(axis, ray)^2, cosine integration over the
        // receiving hemisphere gives E/pi = 1.25 + 0.25 * dot(axis, normal)^2.
        let axis = crate::unit([2., 3., -4.]).unwrap();
        let (width, height) = (128, 64);
        let mut sky = Vec::with_capacity(width * height);
        for row in 0..height {
            let (r, y) = (PI * (row as f32 + 0.5) / height as f32).sin_cos();
            for col in 0..width {
                let (s, c) = (TAU * ((col as f32 + 0.5) / width as f32 - 0.5)).sin_cos();
                sky.push([1. + crate::dot(axis, [r * c, y, r * s]).powi(2); 4]);
            }
        }
        let mut scene = BakeScene::new(vec![], vec![], vec![]).unwrap();
        let light = Lighting {
            sun: crate::Sun::OFF,
            sky_rgb_nits: [1.; 3],
            environment: Some(
                scene
                    .add_sky_map(crate::Texture::new(width, height, sky).unwrap(), 0.)
                    .unwrap(),
            ),
        };
        let settings = ProbeSettings {
            backend: crate::BakeBackend::Cpu,
            rays_per_probe: 4096,
            ..Default::default()
        };
        let l1 = scene.bake_probes(light, settings).unwrap();
        let l2 = scene
            .bake_probes(
                light,
                ProbeSettings {
                    sh_order: ProbeShOrder::L2,
                    ..settings
                },
            )
            .unwrap();
        assert_eq!(l1.sh_order(), ProbeShOrder::L1);
        assert_eq!(l2.sh_order(), ProbeShOrder::L2);
        // Single-key, one-leaf volume: 4 header, 3 node and 2 visibility texels.
        let start = 9 * 16;
        assert_eq!(
            &l1.rgba32f()[start..start + 4 * 16],
            &l2.rgba32f()[start..start + 4 * 16]
        );
        let red: [f32; 9] = std::array::from_fn(|i| {
            let at = start + i * 16;
            f32::from_le_bytes(l2.rgba32f()[at..at + 4].try_into().unwrap())
        });
        for n in [
            axis,
            [1., 0., 0.],
            [0., 1., 0.],
            [0., 0., 1.],
            crate::unit([1., -1., 1.]).unwrap(),
            crate::unit([3., -2., 0.]).unwrap(),
        ] {
            let [x, y, z] = n;
            let basis = [
                1.,
                x,
                y,
                z,
                x * y,
                y * z,
                x * z,
                x * x - y * y,
                3. * z * z - 1.,
            ];
            let measured = red.iter().zip(basis).map(|(c, b)| c * b).sum::<f32>() / PI;
            let expected = 1.25 + 0.25 * crate::dot(axis, n).powi(2);
            assert!(
                (expected - measured).abs() < 0.002,
                "n={n:?}, expected {expected}, measured {measured}"
            );
        }
    }

    #[test]
    fn ray_dump_matches_the_projected_transport_and_input_order() {
        let scene = BakeScene::new(
            vec![crate::Triangle {
                positions: [[-2., 0., -2.], [0., 0., 2.], [2., 0., -2.]],
                material: 0,
                uv: [[0.; 2]; 3],
                uv1: [[0.; 2]; 3],
            }],
            vec![crate::Material {
                diffuse: [0.; 3],
                emissive_nits: [1., 2., 3.],
                ..Default::default()
            }],
            vec![],
        )
        .unwrap();
        let light = Lighting {
            sun: crate::Sun::OFF,
            environment: None,
            sky_rgb_nits: [0.01; 3],
        };
        let positions = [[0., 0.3, 0.], [42., 3., 1.]];
        let samples = 31;
        let mut raw = Vec::new();
        let sh = scene
            .probe_sh_reference(&positions, light, samples, Some(&mut raw))
            .unwrap();
        assert_eq!(
            sh,
            scene
                .probe_sh_reference(&positions, light, samples, None)
                .unwrap()
        );
        assert_ne!(sh[0][0], sh[1][0]);
        let triples: Vec<Vec3> = raw
            .as_chunks::<12>()
            .0
            .iter()
            .map(|bytes| {
                std::array::from_fn(|i| {
                    f32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap())
                })
            })
            .collect();
        assert_eq!(raw.len(), (positions.len() + 1) * samples as usize * 12);
        for j in 0..samples {
            let dir = probe_ray(j, samples);
            assert_eq!(triples[j as usize], dir);
            for (i, p) in positions.iter().enumerate() {
                let mut seed = j;
                assert_eq!(
                    triples[(i + 1) * samples as usize + j as usize],
                    scene.incoming(*p, dir, light, &mut seed)
                );
            }
        }
    }

    #[test]
    fn quadratic_projection_recovers_rotated_legendre_kernel() {
        for ray in 0..17 {
            let dir = probe_ray(ray, 17);
            for receiver in 0..19 {
                let n @ [x, y, z] = probe_ray(receiver, 19);
                let basis = [x * y, y * z, x * z, x * x - y * y, 3. * z * z - 1.];
                let fitted: f32 = quadratic_sh(dir)[4..]
                    .iter()
                    .zip(basis)
                    .map(|(a, b)| a * b)
                    .sum();
                let dot = crate::dot(dir, n);
                assert!((fitted - 0.625 * (3. * dot * dot - 1.)).abs() < 1e-6);
            }
        }
    }
    #[test]
    fn sky_scenarios_share_a_leaf_and_survive_serialization() {
        let scene = BakeScene::new(vec![], vec![], vec![]).unwrap();
        let sky = Lighting {
            sun: crate::Sun::OFF,
            environment: None,
            sky_rgb_nits: [1.; 3],
        };
        let volume = scene
            .bake_probes(
                [
                    sky,
                    Lighting {
                        sky_rgb_nits: [0.25; 3],
                        ..sky
                    },
                ],
                ProbeSettings {
                    backend: crate::BakeBackend::Cpu,
                    ..Default::default()
                },
            )
            .unwrap();
        let mut file = vec![];
        volume.write(&mut file).unwrap();
        assert_eq!(
            BakedLighting::from_bytes(&file).unwrap().rgba32f(),
            volume.rgba32f()
        );
        let read = |t: usize| f32::from_le_bytes(file[8 + 16 * t..12 + 16 * t].try_into().unwrap());
        assert_eq!(read(1), 1.);
        assert!((read(9) - PI).abs() < 1e-5);
        assert!((read(13) - 0.25 * PI).abs() < 1e-5);
        // Invalid probe reference in leaf zero.
        file[88..92].copy_from_slice(&99f32.to_le_bytes());
        assert!(BakedLighting::from_bytes(&file).is_err());
    }
}
