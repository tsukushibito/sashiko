use crate::{
    BakeError, BakeScene, Lighting, ReflectionProbeDesc, ReflectionReceiver, Vec3, dot,
    reflection_quality::{WIDTH, projected_ray, sharp_preview},
    reflections::{direction, filter},
    sub, unit,
};
use rayon::prelude::*;
use std::collections::HashSet;
type FitResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy)]
struct Sample {
    position: Vec3,
    normal: Vec3,
    reflected: Vec3,
    roughness: f32,
    expected: Vec3,
    sky: Vec3,
    response: Vec3,
    holdout: usize,
}

#[derive(Clone, Copy, Default)]
struct Term {
    weight: f32,
    color: Vec3,
    slot: usize,
}

#[derive(Clone, Copy, Default)]
struct Blend([Term; 4]);

impl Blend {
    fn add(&mut self, mut term: Term, limit: usize) {
        for t in &mut self.0[..limit] {
            if term.weight > t.weight || (term.weight == t.weight && term.slot < t.slot) {
                std::mem::swap(t, &mut term);
            }
        }
    }

    fn error(&self, site: &Sample) -> f32 {
        let mut sum = [0.; 3];
        let mut total = 0.;
        for t in self.0 {
            total += t.weight;
            for (s, c) in sum.iter_mut().zip(t.color) {
                *s += t.weight * c;
            }
        }
        let mut e = 0.;
        for (k, s) in sum.into_iter().enumerate() {
            let predicted =
                s / total.max(1.) * site.response[k] + (1. - total).max(0.) * site.sky[k];
            // Relative changes in dark recesses matter as well as bright facades.
            e += (predicted.ln_1p() - site.expected[k].ln_1p()).abs();
        }
        e
    }
}

// Mirrors capture_visibility in reflection_probes.hlsli. Only the angular
// texels touched by the observed surfaces require a bake-time depth query.
fn visibility(offset: Vec3, normal: Vec3, mut depth: impl FnMut(usize, usize, Vec3) -> f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let d = dot(offset, offset).sqrt();
    if d < 0.001 {
        return 1.;
    }
    let plane = dot(normal, offset);
    if plane > 0. {
        return 0.;
    }
    let x = (0.5 + offset[2].atan2(offset[0]) / TAU) * 128. - 0.5;
    let y = (offset[1] / d).clamp(-1., 1.).acos() / PI * 64. - 0.5;
    let fx = x - x.floor();
    let fy = y - y.floor();
    let mut visible = 0.;
    for (j, wy) in [1. - fy, fy].into_iter().enumerate() {
        for (i, wx) in [1. - fx, fx].into_iter().enumerate() {
            let col = (x.floor() as i32 + i as i32).rem_euclid(128) as usize;
            let row = (y.floor() as i32 + j as i32).clamp(0, 63) as usize;
            let tap = direction(col, row, 128, 64);
            let denom = dot(normal, tap);
            let target = if denom < -0.0001 {
                (plane / denom).clamp(0.8 * d, 1.2 * d)
            } else {
                d
            };
            let bias = 0.015f32.max(0.002 * d) / denom.abs().max(0.2);
            if depth(col, row, tap) >= target - bias {
                visible += wx * wy;
            }
        }
    }
    visible
}

struct Candidate {
    probe: ReflectionProbeDesc,
    terms: Vec<(usize, Term)>,
}

/// Stop at the traced world (including the fade at its outer surfaces).
/// Preserve asymmetric clearance around a capture and never shrink a face.
fn expanded_box(p: ReflectionProbeDesc, lo: Vec3, hi: Vec3) -> Option<ReflectionProbeDesc> {
    let mut next = p;
    for k in 0..3 {
        let x = p.position[k];
        next.min[k] = (p.min[k] - (x - p.min[k]).max(p.blend_distance))
            .max(lo[k] - p.blend_distance)
            .min(p.min[k]);
        next.max[k] = (p.max[k] + (p.max[k] - x).max(p.blend_distance))
            .min(hi[k] + p.blend_distance)
            .max(p.max[k]);
    }
    (next != p).then_some(next)
}

impl Candidate {
    fn gain(&self, sites: &[Sample], blends: &[Blend], errors: &[f32], slot: usize) -> [f64; 2] {
        let mut gain = [0.; 2];
        for &(j, t) in &self.terms {
            let mut blend = blends[j];
            // The new slot follows every occupied slot, so a tie cannot displace it.
            if t.weight <= blend.0[3].weight {
                continue;
            }
            blend.add(Term { slot, ..t }, 4);
            gain[sites[j].holdout] += f64::from(errors[j] - blend.error(&sites[j]));
        }
        gain
    }

    fn fit_extent(
        &mut self,
        bounds: Option<(Vec3, Vec3)>,
        sites: &[Sample],
        blends: &[Blend],
        errors: &[f32],
        slot: usize,
        observe: impl FnOnce(ReflectionProbeDesc) -> FitResult<CaptureObservations>,
    ) -> FitResult<([f64; 2], usize)> {
        let mut gain = self.gain(sites, blends, errors, slot);
        let mut accepted = 0;
        let Some((lo, hi)) = bounds else {
            return Ok((gain, accepted));
        };
        let trials: Vec<_> = std::iter::successors(expanded_box(self.probe, lo, hi), |&p| {
            expanded_box(p, lo, hi)
        })
        .collect();
        if let Some(&largest) = trials.last() {
            let observations = observe(largest)?;
            // Even a rejected box is expanded further. All trial scores therefore
            // depend on the same prior blend. Bound live proposals and compare in order.
            for batch in trials.chunks(4) {
                let proposals: Vec<_> = batch
                    .par_iter()
                    .map(|&p| {
                        let proposal = observations.candidate(p, sites, blends);
                        let score = proposal.gain(sites, blends, errors, slot);
                        (proposal, score)
                    })
                    .collect();
                for (proposal, next_gain) in proposals {
                    if (0..2).all(|half| next_gain[half] > gain[half]) {
                        gain = next_gain;
                        *self = proposal;
                        accepted += 1;
                    }
                }
            }
        }
        Ok((gain, accepted))
    }

    fn new(
        scene: &BakeScene,
        probe: ReflectionProbeDesc,
        sites: &[Sample],
        light: Lighting,
    ) -> Self {
        CaptureObservations::new(scene, probe, sites, light).candidate(probe, sites, &[])
    }
}

fn edge_distance(probe: &ReflectionProbeDesc, p: Vec3) -> f32 {
    (0..3)
        .map(|k| (p[k] - probe.min[k]).min(probe.max[k] - p[k]))
        .fold(f32::INFINITY, f32::min)
}

// Every smaller box shares these observations at the same capture origin.
struct CaptureObservations {
    pixels: Vec<Vec3>,
    visible: Vec<(usize, f32)>,
}

impl CaptureObservations {
    fn new(
        scene: &BakeScene,
        probe: ReflectionProbeDesc,
        sites: &[Sample],
        light: Lighting,
    ) -> Self {
        // Each group owns a sparse depth cache. A repeated boundary tap is cheaper
        // than serializing receiver-to-capture visibility across all groups.
        let visible: Vec<_> = sites
            .par_iter()
            .enumerate()
            .with_min_len(256)
            .map_init(std::collections::HashMap::new, |depths, (j, site)| {
                let p = site.position;
                if edge_distance(&probe, p) <= 0.
                    || !scene.receiver_sees_capture(p, site.normal, probe.position)
                {
                    return None;
                }
                let visible = visibility(sub(p, probe.position), site.normal, |x, y, tap| {
                    *depths.entry((x, y)).or_insert_with(|| {
                        scene
                            .trace(probe.position, tap, f32::INFINITY)
                            .map_or(f32::INFINITY, |hit| hit.distance)
                    })
                });
                (visible > 0.).then_some((j, visible))
            })
            .flatten_iter()
            .collect();
        Self::from_visible(scene, probe, light, visible)
    }

    fn from_visible(
        scene: &BakeScene,
        probe: ReflectionProbeDesc,
        light: Lighting,
        visible: Vec<(usize, f32)>,
    ) -> Self {
        let pixels = if visible.is_empty() {
            Vec::new()
        } else {
            sharp_preview(scene, probe.position, light)
        };
        Self { pixels, visible }
    }

    fn candidate(
        &self,
        probe: ReflectionProbeDesc,
        sites: &[Sample],
        blends: &[Blend],
    ) -> Candidate {
        let terms = self
            .visible
            .par_iter()
            .with_min_len(64)
            .filter_map(|&(j, visible)| {
                let site = &sites[j];
                let edge = edge_distance(&probe, site.position);
                let weight = (edge / probe.blend_distance).min(1.) * visible;
                if edge <= 0. || blends.get(j).is_some_and(|b| weight <= b.0[3].weight) {
                    return None;
                }
                let color = filter(
                    &self.pixels,
                    WIDTH,
                    projected_ray(&probe, site.position, site.reflected),
                    site.roughness,
                );
                Some((
                    j,
                    Term {
                        weight,
                        color,
                        slot: 0,
                    },
                ))
            })
            .collect();
        Candidate { probe, terms }
    }
}

#[cfg(feature = "vulkan")]
fn visibility_jobs(
    probe: ReflectionProbeDesc,
    sites: &[Sample],
) -> (Vec<usize>, Vec<crate::SurfaceSample>) {
    sites
        .iter()
        .enumerate()
        .filter(|(_, s)| edge_distance(&probe, s.position) > 0.)
        .map(|(i, s)| {
            (
                i,
                crate::SurfaceSample {
                    position: s.position,
                    normal: s.normal,
                },
            )
        })
        .unzip()
}

#[cfg(feature = "vulkan")]
fn visibility_weights(
    probe: ReflectionProbeDesc,
    sites: &[Sample],
    indices: Vec<usize>,
    depths: Vec<[f32; 4]>,
) -> Vec<(usize, f32)> {
    indices
        .into_par_iter()
        .zip(depths)
        .with_min_len(1024)
        .filter_map(|(i, taps)| {
            if taps[0] < 0. {
                return None;
            }
            let mut taps = taps.into_iter();
            let weight = visibility(
                sub(sites[i].position, probe.position),
                sites[i].normal,
                |_, _, _| taps.next().unwrap(),
            );
            (weight > 0.).then_some((i, weight))
        })
        .collect()
}

#[cfg(feature = "vulkan")]
fn gpu_visible(
    tracer: &mut crate::ray_query::PlacementTracer,
    probe: ReflectionProbeDesc,
    sites: &[Sample],
) -> FitResult<Vec<(usize, f32)>> {
    let (indices, jobs) = visibility_jobs(probe, sites);
    let depths = tracer.depths(probe.position, &jobs)?;
    Ok(visibility_weights(probe, sites, indices, depths))
}

/// Capture with marginal quality gain and representative visible receivers in each octant.
pub struct RankedCapture {
    pub probe: ReflectionProbeDesc,
    pub gain: f64,
    pub receivers: Vec<[f32; 3]>,
}

impl BakeScene {
    fn fit_sites(
        &self,
        spacing: f32,
        light: Lighting,
        rays: impl IntoIterator<Item = (Vec3, Vec3)>,
    ) -> Result<(Vec<Sample>, Vec<Vec3>), BakeError> {
        let rays: Vec<_> = rays.into_iter().collect();
        let sample = |i: usize| -> Result<Option<Sample>, BakeError> {
            let (eye, ray) = rays[i];
            let dir = unit(ray)?;
            let Some((hit, surface)) = self.trace_surface(eye, dir) else {
                return Ok(None);
            };
            let normal = hit.normal;
            let roughness = surface.roughness;
            let view = dir.map(|x| -x);
            let nv = dot(normal, view);
            if hit.backface || nv <= 0. || hit.distance <= 0.01 {
                return Ok(None);
            }
            let p = std::array::from_fn(|k| eye[k] + dir[k] * hit.distance);
            let r = ReflectionReceiver {
                position: p,
                geometric_normal: normal,
                shading_normal: normal,
                view,
                f0: surface.f0,
                roughness,
            };
            let reference = self.reflection_reference(&r, light, 32)?;
            let holdout = i % 2;
            Ok(Some(Sample {
                position: p,
                normal,
                roughness,
                reflected: std::array::from_fn(|k| 2. * nv * normal[k] - view[k]),
                expected: std::array::from_fn(|k| {
                    reference.from_geometry[k] + reference.from_sky[k]
                }),
                sky: reference.unobstructed,
                response: reference.unit_response,
                holdout,
            }))
        };
        let samples: Vec<_> = (0..rays.len())
            .into_par_iter()
            .with_min_len(32)
            .map(sample)
            .collect();
        let mut sites = Vec::new();
        let mut positions = Vec::new();
        let mut cells = HashSet::new();
        for result in samples {
            let Some(site) = result? else { continue };
            let (p, normal) = (site.position, site.normal);
            sites.push(site);
            if site.holdout != 0 {
                continue;
            }
            // Keep the candidate on the receiving side. Limit stand-off in a
            // narrow passage so the proposed capture cannot cross its other wall.
            let start = std::array::from_fn(|k| p[k] + 0.002 * normal[k]);
            let inset = spacing * 0.25;
            let inset = self
                .trace(start, normal, inset)
                .map_or(inset, |hit| hit.distance * 0.5);
            if inset < 0.01 {
                continue;
            }
            let pos: Vec3 = std::array::from_fn(|k| start[k] + inset * normal[k]);
            let cell = pos.map(|x| (x / (spacing * 0.5)).floor() as i32);
            // Distinguish opposing sides inside the same spatial cell.
            let axis = (0..3)
                .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
                .unwrap();
            let side = 2 * axis + usize::from(normal[axis] > 0.);
            if cells.insert((cell, side)) {
                positions.push(pos);
            }
        }
        Ok((sites, positions))
    }

    pub(crate) fn area_receiver_rays(
        &self,
        spacing: f32,
        count: usize,
        salt: usize,
    ) -> Result<Vec<(Vec3, Vec3)>, BakeError> {
        let areas = self.triangles.iter().map(|t| {
            let [a, b, c] = t.positions;
            let n = crate::cross(sub(b, a), sub(c, a));
            f64::from(dot(n, n)).sqrt() * 0.5
        });
        let total: f64 = areas.clone().sum();
        let mut rays = Vec::with_capacity(count);
        let mut end = 0.;
        let mut index = 0usize;
        for (t, area) in self.triangles.iter().zip(areas) {
            end += area;
            while index < count && (index as f64 + 0.5) * total < end * count as f64 {
                let i = index + 1 + salt;
                index += 1;
                let u = ((i as f64 * 0.7548776662466927).fract().sqrt()) as f32;
                let v = (i as f64 * 0.5698402909980532).fract() as f32;
                let [a, b, c] = t.positions;
                let p = std::array::from_fn(|k| a[k] * (1. - u) + u * (b[k] * (1. - v) + c[k] * v));
                let n = t.normal();
                let dir = crate::probes::probe_ray(((index + salt) % count) as u32, count as u32);
                let view = unit(std::array::from_fn(|k| n[k] + 0.7 * dir[k]))?;
                let start = crate::transport::offset(p, n);
                let gap = self
                    .trace(start, view, spacing)
                    .map_or(spacing, |h| h.distance * 0.5);
                if gap > 0.012 {
                    rays.push((
                        std::array::from_fn(|k| start[k] + gap * view[k]),
                        view.map(|x| -x),
                    ));
                }
            }
        }
        Ok(rays)
    }

    // Stratify by surface orientation, material and location. In particular, a small
    // ledge above the street can occupy very little area and be invisible from floor seeds.
    fn stratified_surface_rays(
        &self,
        spacing: f32,
        budget: usize,
    ) -> Result<Vec<(Vec3, Vec3)>, BakeError> {
        let mut cells = std::collections::BTreeMap::new();
        for (index, t) in self.triangles.iter().enumerate() {
            let [a, b, c] = t.positions;
            let centre: Vec3 = std::array::from_fn(|k| (a[k] + b[k] + c[k]) / 3.);
            let n = t.normal();
            let area2 = dot(n, n);
            let axis = (0..3)
                .max_by(|&i, &j| n[i].abs().total_cmp(&n[j].abs()))
                .unwrap();
            let side = 2 * axis + usize::from(n[axis] > 0.);
            let key = (
                centre.map(|x| (x / spacing).floor() as i32),
                side,
                t.material,
            );
            let best = cells.entry(key).or_insert((area2, index));
            if area2 > best.0 {
                *best = (area2, index);
            }
        }
        let count = cells.len().min(budget / 2);
        let mut rays = Vec::with_capacity(2 * count);
        let len = cells.len();
        for (i, (_, index)) in cells.into_values().enumerate() {
            if (i + 1) * count / len == i * count / len {
                continue;
            }
            let t = &self.triangles[index];
            let n = unit(t.normal())?;
            let [a, b, c] = t.positions;
            for bary in [[0.5, 0.25, 0.25], [0.2, 0.4, 0.4]] {
                let p = std::array::from_fn(|k| a[k] * bary[0] + b[k] * bary[1] + c[k] * bary[2]);
                let start = crate::transport::offset(p, n);
                let reach = spacing * 0.25;
                let gap = self
                    .trace(start, n, reach)
                    .map_or(reach, |h| 0.5 * h.distance);
                if gap > 0.012 {
                    rays.push((
                        std::array::from_fn(|k| start[k] + gap * n[k]),
                        n.map(|x| -x),
                    ));
                }
            }
        }
        Ok(rays)
    }

    /// Estimate the marginal radiometric gain of captures throughout the world.
    /// Sample triangles in proportion to world area and trace from their air side.
    /// Receiver rays and their held-out partners do not depend on landmark cameras.
    pub fn ranked_reflection_captures(
        &self,
        light: Lighting,
        spacing: f32,
        limit: usize,
        seed: &[ReflectionProbeDesc],
        backend: crate::BakeBackend,
    ) -> FitResult<Vec<RankedCapture>> {
        light.validate(self)?;
        if !spacing.is_normal() || spacing <= 0. || limit == 0 {
            return Err(BakeError("invalid reflection fit settings").into());
        }
        for probe in seed {
            probe
                .validate()
                .map_err(|_| BakeError("invalid reflection fit box"))?;
        }
        let complexity = self.triangles.len().max(seed.len()).min(limit);
        let count = complexity.saturating_mul(32).clamp(1024, 16384);
        let mut rays = self.area_receiver_rays(spacing, count / 2, 0)?;
        // In a passage, much of the visible wall is seen at grazing incidence.
        // Stratify directions from supported free space as well as by surface
        // area, so an exterior facade cannot consume all of the training sites.
        if !seed.is_empty() {
            let per_eye = (count / 2).div_ceil(seed.len()).clamp(16, 256);
            for (i, eye) in seed.iter().enumerate() {
                for k in 0..per_eye {
                    let mut ray = crate::probes::probe_ray(k as u32, per_eye as u32);
                    let angle = 2.3999631 * i as f32;
                    let (s, c) = angle.sin_cos();
                    // Alternate a full sphere and directions along the horizon.
                    let y = if k % 2 == 0 { ray[1] } else { 0.25 * ray[1] };
                    ray = unit([c * ray[0] - s * ray[2], y, s * ray[0] + c * ray[2]])?;
                    rays.push((eye.position, ray));
                }
            }
        }
        rays.extend(self.stratified_surface_rays(spacing, count / 2)?);
        let (sites, positions) = self.fit_sites(spacing, light, rays)?;
        let bounds = self.bvh.0.first().map(|root| (root.lo, root.hi));
        // A small box can have zero local benefit in an already-covered room,
        // while the same capture sees unrepresented surfaces down a passage.
        // Seed long-range alternatives too, so these origins can enter the fit.
        let wide = seed.iter().filter_map(|p| {
            let (lo, hi) = bounds?;
            let mut wide = *p;
            for _ in 0..3 {
                if let Some(next) = expanded_box(wide, lo, hi) {
                    wide = next;
                } else {
                    break;
                }
            }
            (wide != *p).then_some(wide)
        });
        let mut boxes: Vec<_> = seed.iter().copied().chain(wide).collect();
        boxes.par_extend(
            positions
                .into_par_iter()
                .with_min_len(8)
                .filter_map(|p| self.receiver_box(p, spacing)),
        );
        #[cfg(feature = "vulkan")]
        let mut tracer = if matches!(
            backend,
            crate::BakeBackend::Auto
                | crate::BakeBackend::Vulkan
                | crate::BakeBackend::VulkanRayQuery
        ) {
            match crate::ray_query::PlacementTracer::prepare(self, light) {
                Ok(None) if backend == crate::BakeBackend::VulkanRayQuery => {
                    return Err("placement ray queries unavailable".into());
                }
                Ok(value) => value,
                Err(e) if backend == crate::BakeBackend::Auto => {
                    eprintln!("Placement Ray Query initialization: {e}");
                    None
                }
                Err(e) => return Err(e),
            }
        } else {
            None
        };
        #[cfg(not(feature = "vulkan"))]
        if backend == crate::BakeBackend::VulkanRayQuery {
            return Err("placement ray queries unavailable".into());
        }
        let cpu_candidates = || {
            boxes
                .par_iter()
                .map(|&p| Candidate::new(self, p, &sites, light))
                .filter(|c| !c.terms.is_empty())
                .collect::<Vec<_>>()
        };
        #[cfg(feature = "vulkan")]
        let mut candidates = if let Some(tracer) = &mut tracer {
            eprintln!("Reflection placement visibility: Vulkan Ray Query");
            let mut candidates = Vec::new();
            for batch in boxes.chunks(16) {
                let jobs: Vec<_> = batch
                    .par_iter()
                    .map(|&p| visibility_jobs(p, &sites))
                    .collect();
                let depths = batch
                    .iter()
                    .zip(jobs)
                    .map(|(p, (indices, jobs))| Ok((indices, tracer.depths(p.position, &jobs)?)))
                    .collect::<FitResult<Vec<_>>>()?;
                candidates.extend(
                    batch
                        .par_iter()
                        .zip(depths)
                        .map(|(&p, (indices, depths))| {
                            let visible = visibility_weights(p, &sites, indices, depths);
                            CaptureObservations::from_visible(self, p, light, visible).candidate(
                                p,
                                &sites,
                                &[],
                            )
                        })
                        .filter(|c| !c.terms.is_empty())
                        .collect::<Vec<_>>(),
                );
            }
            candidates
        } else {
            cpu_candidates()
        };
        #[cfg(not(feature = "vulkan"))]
        let mut candidates = cpu_candidates();
        let mut blends = vec![Blend::default(); sites.len()];
        let mut errors: Vec<_> = sites.iter().map(|s| Blend::default().error(s)).collect();
        let baseline: f64 = errors.iter().map(|&e| f64::from(e)).sum();
        let mut result = Vec::new();
        let mut gains = vec![None; candidates.len()];
        let mut changed = vec![false; sites.len()];
        let mut expansions = 0;
        let mut used_positions = HashSet::new();
        while result.len() < limit {
            let slot = result.len();
            let mut best = None;
            let mut best_gain = 0.;
            candidates
                .par_iter()
                .zip(&mut gains)
                .for_each(|(c, cached)| {
                    cached.get_or_insert_with(|| {
                        let gain = c.gain(&sites, &blends, &errors, slot);
                        2. * gain[0].min(gain[1])
                    });
                });
            for (i, confirmed) in gains.iter().enumerate() {
                let confirmed = confirmed.unwrap();
                if confirmed > best_gain {
                    best = Some(i);
                    best_gain = confirmed;
                }
            }
            let Some(i) = best else { break };
            gains.swap_remove(i);
            let mut c = candidates.swap_remove(i);
            let (gain, grown) = c.fit_extent(bounds, &sites, &blends, &errors, slot, |probe| {
                #[cfg(feature = "vulkan")]
                if let Some(tracer) = &mut tracer {
                    return Ok(CaptureObservations::from_visible(
                        self,
                        probe,
                        light,
                        gpu_visible(tracer, probe, &sites)?,
                    ));
                }
                Ok(CaptureObservations::new(self, probe, &sites, light))
            })?;
            expansions += grown;
            best_gain = 2. * gain[0].min(gain[1]);
            changed.fill(false);
            let mut representatives = [None; 8];
            for (j, t) in c.terms {
                if t.weight <= blends[j].0[3].weight {
                    continue;
                }
                let before = errors[j];
                blends[j].add(Term { slot, ..t }, 4);
                errors[j] = blends[j].error(&sites[j]);
                changed[j] = true;
                let reduction = before - errors[j];
                if reduction > 0. {
                    let offset = sub(sites[j].position, c.probe.position);
                    let sector = usize::from(offset[0] >= 0.)
                        | (usize::from(offset[1] >= 0.) << 1)
                        | (usize::from(offset[2] >= 0.) << 2);
                    let entry = &mut representatives[sector];
                    if entry.is_none_or(|(gain, _)| reduction > gain) {
                        *entry = Some((reduction, sites[j].position));
                    }
                }
            }
            used_positions.insert(c.probe.position.map(f32::to_bits));
            candidates
                .par_iter()
                .zip(&mut gains)
                .for_each(|(other, cached)| {
                    if used_positions.contains(&other.probe.position.map(f32::to_bits)) {
                        *cached = Some(0.);
                    } else if other.terms.iter().any(|(j, _)| changed[*j]) {
                        *cached = None;
                    }
                });
            result.push(RankedCapture {
                probe: c.probe,
                gain: best_gain / baseline.max(f64::EPSILON),
                receivers: representatives
                    .into_iter()
                    .flatten()
                    .map(|(_, p)| p)
                    .collect(),
            });
        }
        // A long tail of barely positive changes overfits individual sampled
        // receivers and crowds the streamed local set. Keep 99% of the measured gain.
        let target = result.iter().map(|c| c.gain).sum::<f64>() * 0.99;
        let mut sum = 0.;
        if let Some(last) = result.iter().position(|c| {
            sum += c.gain;
            sum >= target
        }) {
            result.truncate(last + 1);
        }
        #[cfg(feature = "vulkan")]
        if let Some(tracer) = tracer {
            tracer.finish()?;
        }
        eprintln!("Reflection fit accepted {expansions} influence expansions");
        Ok(result)
    }

    /// Fit the observation-dependent quarter of a supported layout against traced
    /// receiver radiance. Each accepted swap must improve independent rays too.
    /// Returns the number of capture slots replaced.
    pub fn fit_reflection_receivers(
        &self,
        probes: &mut [ReflectionProbeDesc],
        spacing: f32,
        blend_limit: usize,
        light: Lighting,
        rays: impl IntoIterator<Item = (Vec3, Vec3)>,
    ) -> Result<usize, BakeError> {
        light.validate(self)?;
        if !spacing.is_normal() || spacing <= 0. || !(1..=4).contains(&blend_limit) {
            return Err(BakeError("invalid reflection fit settings"));
        }
        for p in probes.iter() {
            p.validate()
                .map_err(|_| BakeError("invalid reflection fit box"))?;
        }
        let movable = probes.len() / 4;
        if movable == 0 {
            return Ok(0);
        }
        let (sites, positions) = self.fit_sites(spacing, light, rays)?;
        if sites.is_empty() {
            return Ok(0);
        }
        let mut layout: Vec<_> = probes
            .iter()
            .map(|&p| Candidate::new(self, p, &sites, light))
            .collect();
        let mut candidates: Vec<_> = positions
            .into_iter()
            .filter_map(|p| self.receiver_box(p, spacing))
            .map(|p| Candidate::new(self, p, &sites, light))
            .filter(|c| !c.terms.is_empty())
            .collect();
        let mut blends = vec![Blend::default(); sites.len()];
        let mut errors = vec![0.; sites.len()];
        let mut replaced = 0;
        for slot in (probes.len() - movable..probes.len()).rev() {
            blends.fill(Blend::default());
            for (i, c) in layout.iter().enumerate().filter(|(i, _)| *i != slot) {
                for &(j, t) in &c.terms {
                    blends[j].add(Term { slot: i, ..t }, blend_limit);
                }
            }
            for ((base, site), e) in blends.iter().zip(&sites).zip(&mut errors) {
                *e = base.error(site);
            }
            let improvement = |c: &Candidate| {
                let mut gains = [0f64; 2];
                for &(j, t) in &c.terms {
                    let mut b = blends[j];
                    b.add(Term { slot, ..t }, blend_limit);
                    gains[sites[j].holdout] += f64::from(errors[j] - b.error(&sites[j]));
                }
                gains
            };
            let current = improvement(&layout[slot]);
            let best = candidates
                .iter()
                .enumerate()
                .map(|(i, c)| (i, improvement(c)))
                .filter(|&(_, gain)| gain[0] > current[0])
                .max_by(|a, b| a.1[0].total_cmp(&b.1[0]));
            if let Some((i, gain)) = best
                && gain[1] > current[1]
            {
                std::mem::swap(&mut layout[slot], &mut candidates[i]);
                probes[slot] = layout[slot].probe;
                replaced += 1;
            }
        }
        Ok(replaced)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "vulkan")]
    #[test]
    #[ignore = "requires Vulkan ray queries"]
    fn placement_visibility_matches_cpu_across_receiver_batches() {
        let scene = BakeScene::new(
            vec![crate::Triangle {
                positions: [[1., -2., -2.], [1., 2., -2.], [1., 0., 2.]],
                uv: [[0.; 2]; 3],
                uv1: [[0.; 2]; 3],
                material: 0,
            }],
            vec![crate::BakeMaterial::default()],
            vec![],
        )
        .unwrap();
        let light = Lighting {
            environment: None,
            sky_rgb_nits: [1.; 3],
            sun: crate::Sun::OFF,
        };
        let probe = ReflectionProbeDesc {
            position: [0.; 3],
            min: [-3.; 3],
            max: [3.; 3],
            blend_distance: 0.1,
        };
        let sites: Vec<_> = (0..8201)
            .map(|i| {
                let (x, n) = match i % 4 {
                    0 => (2., -1.),  // behind the triangle
                    1 => (-2., 1.),  // visible through the longitude seam
                    2 => (-2., -1.), // facing away
                    _ => (0.5, -1.), // in front of the triangle
                };
                Sample {
                    position: [x, 0., 0.],
                    normal: [n, 0., 0.],
                    reflected: [n, 0., 0.],
                    roughness: 0.5,
                    expected: [0.; 3],
                    sky: [0.; 3],
                    response: [1.; 3],
                    holdout: 0,
                }
            })
            .collect();
        let reference = CaptureObservations::new(&scene, probe, &sites, light).visible;
        assert!(reference.iter().all(|&(i, _)| i % 2 == 1));
        assert_eq!(reference.len(), 4100);
        let mut tracer = crate::ray_query::PlacementTracer::prepare(&scene, light)
            .unwrap()
            .expect("Vulkan Ray Query");
        let visible = gpu_visible(&mut tracer, probe, &sites).unwrap();
        assert_eq!(visible, reference);
        tracer.finish().unwrap();
    }

    #[test]
    fn a_capture_spans_a_uniform_region_and_stops_at_a_radiance_change() {
        let scene = BakeScene::new(vec![], vec![], vec![]).unwrap();
        let probe = ReflectionProbeDesc {
            position: [0., 1., 0.],
            min: [-1., -0.1, -1.],
            max: [1., 2., 1.],
            blend_distance: 0.1,
        };
        // Each half observes each distance. Local capture radiance is zero;
        // the sky returns white. Only the distant receivers change between trials.
        let fit = |far: f32| {
            let mut sites = Vec::new();
            for x in [0.5, 1.5, 3.5] {
                for holdout in 0..2 {
                    sites.push(Sample {
                        position: [x, 0., 0.],
                        normal: [0., 1., 0.],
                        reflected: [0., 1., 0.],
                        roughness: 0.5,
                        expected: [if x > 2. { far } else { 0. }; 3],
                        sky: [1.; 3],
                        response: [1.; 3],
                        holdout,
                    });
                }
            }
            let blends = vec![Blend::default(); sites.len()];
            let errors: Vec<_> = sites.iter().zip(&blends).map(|(s, b)| b.error(s)).collect();
            let light = Lighting::uniform_sky([0.; 3]);
            let mut c = Candidate::new(&scene, probe, &sites, light);
            c.fit_extent(
                Some(([-4., 0., -1.], [4., 2., 1.])),
                &sites,
                &blends,
                &errors,
                0,
                |p| Ok(CaptureObservations::new(&scene, p, &sites, light)),
            )
            .unwrap();
            c.probe.max[0]
        };
        assert!(fit(0.) >= 3.5);
        assert!((1.5..3.5).contains(&fit(1.)));
    }

    #[test]
    fn grazing_fold_is_visible_but_a_wall_in_front_or_behind_rejects_the_capture() {
        let offset = [6.75, -1.36, 0.2];
        let n = [0., 1., 0.];
        // One centimetre of curvature measured perpendicular to the receiver.
        let hit = |_: usize, _: usize, tap: Vec3| (offset[1] + 0.01) / tap[1];
        assert!((visibility(offset, n, hit) - 1.).abs() < 1e-5);
        assert_eq!(visibility(offset, n, |_, _, _| 2.), 0.);
        assert_eq!(visibility(offset, [0., -1., 0.], hit), 0.);
    }

    #[test]
    fn candidate_comparison_obeys_blend_budget_and_stable_slot_ties() {
        let mut b = Blend::default();
        for (slot, weight) in [(8, 1.), (2, 0.9), (4, 1.), (1, 0.5)] {
            b.add(
                Term {
                    weight,
                    slot,
                    ..Term::default()
                },
                2,
            );
        }
        assert_eq!([b.0[0].slot, b.0[1].slot], [4, 8]);
        assert_eq!(b.0[2].weight, 0.);
    }
}
