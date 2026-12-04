//! Floor-supported captures for architectural scenes. Candidates compete at the
//! receiving surfaces using the same inward fade and normalization as the shader.
use super::{
    BakeError, BakeScene, Cell, Grid, RADIUS, ReflectionPlacementSettings, ReflectionProbeDesc,
    classify_patches, visible_patch,
};
use rayon::prelude::*;

#[derive(Clone, Copy, Default)]
struct Blend {
    raw: f64,
    response: f64,
}

impl Blend {
    fn add(self, other: Self) -> Self {
        Self {
            raw: self.raw + other.raw,
            response: self.response + other.response,
        }
    }

    fn value(self) -> f64 {
        self.response / self.raw.max(1.)
    }
}

struct Proposal {
    probe: ReflectionProbeDesc,
    samples: Vec<(usize, Blend)>,
}

fn proposal(
    scene: &BakeScene,
    grid: &Grid,
    cell: Cell,
    support: u32,
    settings: ReflectionPlacementSettings,
) -> Result<Option<Proposal>, BakeError> {
    let s = settings.spacing;
    let fade = settings.blend_distance.min(s * 0.25);
    let mut position = grid.world(grid.patches[support as usize].centroid);
    // An averaged patch can fall into a hole. Reacquire the actual support
    // with a short ray, then test the whole segment up to the capture.
    let tolerance = s * 0.25;
    position[1] += tolerance;
    let Some(hit) = scene.trace(position, [0., -1., 0.], 2. * tolerance) else {
        return Ok(None);
    };
    if hit.backface || hit.normal[1] < std::f32::consts::FRAC_1_SQRT_2 {
        return Ok(None);
    }
    let floor = position[1] - hit.distance;
    position[1] = floor.next_up();
    if scene
        .trace(position, [0., 1., 0.], settings.capture_height)
        .is_some()
    {
        return Ok(None);
    }
    position[1] = floor + settings.capture_height;
    if settings
        .bounds
        .is_some_and(|(lo, hi)| (0..3).any(|i| position[i] < lo[i] || position[i] > hi[i]))
    {
        return Ok(None);
    }
    let reach = s * RADIUS as f32;
    let mut probe = ReflectionProbeDesc {
        position,
        min: position,
        max: position,
        blend_distance: fade,
    };
    probe.min[1] = floor - fade;
    let mut blocked = 1 << 2;
    for direction in [0, 1, 3, 4, 5] {
        let axis = direction / 2;
        let sign = if direction % 2 == 1 { 1. } else { -1. };
        let mut ray = [0.; 3];
        ray[axis] = sign;
        let hit = scene.trace(position, ray, reach);
        if hit.as_ref().is_some_and(|h| h.distance < fade * 0.25) {
            return Ok(None);
        }
        if hit.is_some() {
            blocked |= 1 << direction;
        }
        let distance = hit.map_or(reach, |h| h.distance) + fade;
        if sign > 0. {
            probe.max[axis] += distance;
        } else {
            probe.min[axis] -= distance;
        }
    }
    probe
        .validate()
        .map_err(|_| BakeError("unrepresentable supported reflection box"))?;
    let mut probe = super::fit_visible_faces(scene, grid, cell, probe)?;
    // An unobstructed axis does not establish visibility at the far corners
    // of an AABB. Limit horizontal overlap to neighboring support patches.
    for axis in [0, 2] {
        let extent = 1.5 * s + fade;
        probe.min[axis] = probe.min[axis].max(position[axis] - extent);
        probe.max[axis] = probe.max[axis].min(position[axis] + extent);
    }
    scene.clip_reflection_slabs(&mut probe);
    let mut samples = Vec::new();
    let cell_at = |point: [f32; 3]| {
        std::array::from_fn(|i| {
            ((f64::from(point[i]) - grid.origin[i]) / grid.spacing).floor() as i32
        })
    };
    for id in grid.patches_in(cell_at(probe.min), cell_at(probe.max)) {
        let patch = &grid.patches[id as usize];
        let target = grid.world(patch.centroid);
        let inside = (0..3)
            .map(|k| (target[k] - probe.min[k]).min(probe.max[k] - target[k]))
            .fold(f32::INFINITY, f32::min);
        let raw = f64::from((inside / probe.blend_distance).clamp(0., 1.));
        if raw == 0. {
            continue;
        }
        // Penalize an occluded contribution by the value of a visible receiver
        // at the search radius. Sky carries zero local influence.
        let response = visible_patch(scene, position, target, patch.face, s * 0.05).map_or(
            -1. / (1. + f64::from(RADIUS * RADIUS)),
            |(distance, _)| {
                let outward = 0x3f ^ (1 << (patch.face ^ 1));
                let mismatch = ((patch.blocked ^ blocked) & outward).count_ones();
                1. / ((1. + f64::from(distance / s).powi(2)) * (1. + f64::from(mismatch)))
            },
        );
        samples.push((
            id as usize,
            Blend {
                raw,
                response: raw * response,
            },
        ));
    }
    Ok(Some(Proposal { probe, samples }))
}

pub(super) fn place(
    scene: &BakeScene,
    mut grid: Grid,
    settings: ReflectionPlacementSettings,
) -> Result<Vec<ReflectionProbeDesc>, BakeError> {
    classify_patches(scene, &mut grid, settings.spacing);
    let importance: Vec<_> = grid
        .patches
        .par_iter()
        .with_min_len(128)
        .map(|patch| {
            let target = grid.world(patch.centroid);
            let visibility = settings
                .observers
                .iter()
                .filter_map(|&eye| {
                    visible_patch(scene, eye, target, patch.face, settings.spacing * 0.05)
                })
                .map(|(distance, _)| 1. / (1. + (distance / (settings.spacing * 4.)).powi(2)))
                .fold(0., f32::max);
            let priority = if settings.observers.is_empty() {
                1.
            } else {
                0.02 + visibility
            };
            // Cap area per oriented voxel to prevent overlapping detail geometry
            // from receiving more budget than a continuous wall of the same size.
            patch.area.min(1.) * f64::from(priority) * (1. + f64::from(patch.blocked.count_ones()))
        })
        .collect();
    let mut floors: Vec<_> = grid
        .cells
        .iter()
        .filter(|(_, faces)| faces[3] != super::EMPTY)
        .map(|(&cell, faces)| (cell, faces[3]))
        .collect();
    floors.sort_unstable();
    let mut proposals = Vec::new();
    let mut total = 0;
    // Bound speculative visibility work, and apply the budget in floor order.
    for batch in floors.chunks(32) {
        let batch: Vec<_> = batch
            .par_iter()
            .map(|&(cell, id)| proposal(scene, &grid, cell, id, settings))
            .collect();
        for item in batch {
            let Some(p) = item? else { continue };
            total += p.samples.len();
            if total > 4_194_304 {
                return Err(BakeError(
                    "supported reflection visibility budget exceeded; increase spacing or restrict bounds",
                ));
            }
            proposals.push(p);
        }
    }
    let mut blended = vec![Blend::default(); grid.patches.len()];
    let mut selected = Vec::new();
    while selected.len() < settings.max_probes {
        let mut winner = None;
        let mut best = 0.;
        for (index, p) in proposals.iter().enumerate() {
            let gain = p
                .samples
                .iter()
                .map(|&(id, sample)| {
                    importance[id] * (blended[id].add(sample).value() - blended[id].value())
                })
                .sum();
            if gain > best {
                best = gain;
                winner = Some(index);
            }
        }
        let Some(index) = winner else { break };
        let p = proposals.swap_remove(index);
        for (id, sample) in p.samples {
            blended[id] = blended[id].add(sample);
        }
        selected.push(p.probe);
    }
    Ok(selected)
}
