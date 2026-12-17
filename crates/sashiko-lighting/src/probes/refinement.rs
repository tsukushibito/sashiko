use super::{BakeScene, Lighting, Vec3, corner, probe_ray};
use std::{
    cell::OnceCell,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{LazyLock, Mutex},
};

// Compare the incident field using the same directions and bounce seeds at
// every position, so independent sampling noise does not drive subdivision.
const PILOT_RAYS: usize = 32;
static DIRECTIONS: LazyLock<[Vec3; PILOT_RAYS]> =
    LazyLock::new(|| std::array::from_fn(|i| probe_ray(i as u32, PILOT_RAYS as u32)));
// Require a larger reduction in local squared error before allocating the
// last subdivision, which covers four times less surface per added cell.
const COARSE_RMS_GAIN: f64 = 0.12;
const FINE_RMS_GAIN: f64 = 0.50;

#[derive(Clone, Copy, Default)]
struct Gain {
    squared: f64,
    energy: f64,
    coverage_change: i32,
    receiver_gain: bool,
}

type Radiance = [Vec3; PILOT_RAYS];

// Only shared within one scoring frontier, where scene, lights and pilot
// directions are fixed. Adjacent cells sample many identical world positions.
type FieldKey = ([u32; 3], usize);
#[derive(Default)]
pub(super) struct PilotFields([Mutex<HashMap<FieldKey, Radiance>>; 32]);

impl PilotFields {
    fn sample(
        &self,
        position: Vec3,
        scenario: usize,
        trace: impl FnOnce() -> Radiance,
    ) -> Radiance {
        let key = (position.map(f32::to_bits), scenario);
        let mut hash = DefaultHasher::new();
        key.hash(&mut hash);
        let shard = &self.0[hash.finish() as usize % self.0.len()];
        if let Some(value) = shard.lock().unwrap().get(&key) {
            return *value;
        }
        let value = trace();
        shard.lock().unwrap().insert(key, value);
        value
    }
}

struct Support {
    position: Vec3,
    valid: bool,
    depths: [Vec3; 2],
}

impl Support {
    fn new(scene: &BakeScene, grid: Vec3, size: f32, receivers: &[bool]) -> Self {
        let (offset, valid) = scene.place_probe(grid, size, receivers);
        let position = std::array::from_fn(|a| grid[a] + offset[a]);
        let depths = std::array::from_fn(|side| {
            std::array::from_fn(|a| {
                let mut ray = [0.; 3];
                ray[a] = if side == 0 { -1. } else { 1. };
                scene
                    .trace(position, ray, 2. * size)
                    .map_or(f32::INFINITY, |h| h.distance)
            })
        });
        Self {
            position,
            valid,
            depths,
        }
    }

    // Same six directional depths, normal bias and fade as sample_probe_volume.
    fn visibility(&self, p: Vec3, normal: Vec3, size: f32) -> f32 {
        if !self.valid {
            return 0.;
        }
        let delta = crate::sub(p, self.position);
        let behind = crate::dot(delta, normal) > 0.;
        let fade = (size * 0.05).max(1e-6);
        (0..3)
            .map(|a| {
                let bias = if behind && delta[a] != 0. {
                    (delta[a].signum() * normal[a]).max(0.) * fade
                } else {
                    0.
                };
                let depth = self.depths[usize::from(delta[a] >= 0.)][a];
                (1. + (depth - delta[a].abs() - bias) / fade).clamp(0., 1.)
            })
            .fold(1., f32::min)
    }
}

struct Pilot<'a, const N: usize> {
    scene: &'a BakeScene,
    lights: &'a [Lighting; N],
    order: crate::ProbeShOrder,
    receivers: &'a [bool],
    points: [Vec3; 8],
    supports: [OnceCell<Support>; 8],
    size: f32,
    fields: [[OnceCell<Radiance>; 8]; N],
    shared: Option<&'a PilotFields>,
}

impl<const N: usize> Pilot<'_, N> {
    fn sample(&self, p: Vec3, scenario: usize) -> Radiance {
        let trace = || {
            std::array::from_fn(|i| {
                let mut seed = i as u32;
                self.scene
                    .incoming(p, DIRECTIONS[i], self.lights[scenario], &mut seed)
            })
        };
        match self.shared {
            Some(fields) => fields.sample(p, scenario, trace),
            None => trace(),
        }
    }

    fn estimate(
        &self,
        p: Vec3,
        normal: Vec3,
        local: Vec3,
        scenario: usize,
        cosines: &[f64; PILOT_RAYS],
    ) -> ([f64; 3], bool) {
        let mut sum = [0.; 3];
        let mut total = 0.;
        for (i, grid) in self.points.iter().enumerate() {
            let support = self.supports[i]
                .get_or_init(|| Support::new(self.scene, *grid, self.size, self.receivers));
            let w = corner(i)
                .into_iter()
                .zip(local)
                .map(|(bit, t)| if bit == 0 { 1. - t } else { t })
                .product::<f32>()
                * support.visibility(p, normal, self.size);
            if w <= 0. {
                continue;
            }
            total += f64::from(w);
            let field =
                self.fields[scenario][i].get_or_init(|| self.sample(support.position, scenario));
            for (channel, value) in sum.iter_mut().zip(irradiance(field, cosines)) {
                *channel += f64::from(w) * value;
            }
        }
        (sum.map(|v| (v / total.max(1e-6)).max(0.)), total >= 1e-6)
    }
}

fn irradiance(field: &Radiance, cosines: &[f64; PILOT_RAYS]) -> [f64; 3] {
    std::array::from_fn(|c| {
        field
            .iter()
            .zip(cosines)
            .map(|(rgb, w)| f64::from(rgb[c]) * w)
            .sum()
    })
}

impl<'a, const N: usize> Pilot<'a, N> {
    fn new(
        scene: &'a BakeScene,
        lights: &'a [Lighting; N],
        lo: Vec3,
        size: f32,
        receivers: &'a [bool],
        order: crate::ProbeShOrder,
        shared: Option<&'a PilotFields>,
    ) -> Self {
        Self {
            scene,
            shared,
            lights,
            receivers,
            order,
            size,
            points: std::array::from_fn(|i| {
                let bits = corner(i);
                std::array::from_fn(|a| lo[a] + size * bits[a] as f32)
            }),
            fields: std::array::from_fn(|_| Default::default()),
            supports: Default::default(),
        }
    }

    fn measure_gain(
        &self,
        p: Vec3,
        normal: Vec3,
        local: Vec3,
        children: &[OnceCell<Self>; 8],
        gains: &mut [[Gain; 8]; N],
        receiver: bool,
    ) {
        let side = local.map(|x| usize::from(x >= 0.5));
        let child_id = side[0] + 2 * side[1] + 4 * side[2];
        let child_local = std::array::from_fn(|a| 2. * local[a] - side[a] as f32);
        let dots = DIRECTIONS.map(|d| f64::from(crate::dot(d, normal)));
        let cosines = dots.map(|d| d.max(0.));
        // Evaluate the cosine-convolved SH projection at this normal. The
        // factor of 1/4 puts spherical quadrature on the same scale as the
        // direct cosine-weighted reference above the receiving surface.
        let kernel = dots.map(|d| {
            let quadratic = if self.order == crate::ProbeShOrder::L2 {
                0.625 * (3. * d * d - 1.)
            } else {
                0.
            };
            (1. + 2. * d + quadratic) * 0.25
        });
        for (scenario, octants) in gains.iter_mut().enumerate() {
            let actual = irradiance(
                &self.sample(crate::transport::offset(p, normal), scenario),
                &cosines,
            );
            let (coarse, supported) = self.estimate(p, normal, local, scenario, &kernel);
            let error = |prediction: [f64; 3]| {
                actual
                    .into_iter()
                    .zip(prediction)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0., f64::max)
            };
            let before = error(coarse);
            let peak = actual.into_iter().chain(coarse).fold(0., f64::max);
            let child = children[child_id].get_or_init(|| {
                let lo =
                    std::array::from_fn(|a| self.points[0][a] + side[a] as f32 * self.size * 0.5);
                Self::new(
                    self.scene,
                    self.lights,
                    lo,
                    self.size * 0.5,
                    self.receivers,
                    self.order,
                    self.shared,
                )
            });
            let (fine, fine_supported) = child.estimate(p, normal, child_local, scenario, &kernel);
            let after = error(fine);
            let gain = &mut octants[child_id];
            gain.receiver_gain |= receiver && before - after > 0.18 * peak;
            if receiver {
                gain.coverage_change += i32::from(fine_supported) - i32::from(supported);
            }
            gain.squared += before * before - after * after;
            gain.energy += peak * peak;
        }
    }
}

impl BakeScene {
    pub(super) fn probe_cell_needs_detail<const N: usize>(
        &self,
        lo: Vec3,
        size: f32,
        lights: &[Lighting; N],
        receivers: &[bool],
        finest: bool,
        order: crate::ProbeShOrder,
    ) -> bool {
        self.probe_cell_gain(lo, size, lights, receivers, finest, order, None) > 0.
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn probe_cell_gain<const N: usize>(
        &self,
        lo: Vec3,
        size: f32,
        lights: &[Lighting; N],
        receivers: &[bool],
        finest: bool,
        order: crate::ProbeShOrder,
        shared: Option<&PilotFields>,
    ) -> f64 {
        let mut gains = [[Gain::default(); 8]; N];
        let pilot = Pilot::new(self, lights, lo, size, receivers, order, shared);
        let children = Default::default();
        let mut plane: Option<(Vec3, Vec3)> = None;
        // Keep folds and separate layers represented on the coarser levels.
        // At the final level require a measured improvement in irradiance.
        let mut samples = Vec::new();
        let crease =
            self.visit_probe_receivers(lo, size, receivers, |p, normal, local, receiver| {
                if !finest {
                    let (anchor, n) = *plane.get_or_insert((p, normal));
                    if crate::dot(n, normal).abs() < 0.85
                        || crate::dot(n, crate::sub(p, anchor)).abs() > 0.125 * size
                    {
                        return true;
                    }
                }
                samples.push((p, normal, local, receiver));
                false
            });
        if crease {
            return 1.;
        }
        for (p, normal, local, receiver) in samples {
            pilot.measure_gain(p, normal, local, &children, &mut gains, receiver);
        }
        gains
            .iter()
            .map(|octants| {
                let sum: f64 = octants.iter().map(|g| g.squared).sum();
                let energy: f64 = octants.iter().map(|g| g.energy).sum();
                let coverage: i32 = octants.iter().map(|g| g.coverage_change).sum();
                let admitted = if finest {
                    (coverage >= 0 && sum > FINE_RMS_GAIN.powi(2) * energy)
                        || octants
                            .iter()
                            .any(|g| g.receiver_gain && g.coverage_change >= 0 && g.squared > 0.)
                } else {
                    octants
                        .iter()
                        .any(|g| g.squared > COARSE_RMS_GAIN.powi(2) * g.energy)
                };
                if admitted {
                    octants.iter().map(|g| g.squared.max(0.)).sum::<f64>()
                        / energy.max(f64::EPSILON)
                } else {
                    0.
                }
            })
            .fold(0., f64::max)
    }

    fn visit_probe_receivers(
        &self,
        lo: Vec3,
        size: f32,
        receivers: &[bool],
        mut visit: impl FnMut(Vec3, Vec3, Vec3, bool) -> bool,
    ) -> bool {
        // Project onto actual alpha-tested surfaces, including walls and the
        // underside of overhangs. Include faces exactly on an octree boundary.
        for axis in [1, 0, 2] {
            for (u, v) in [
                (0.5, 0.5),
                (0.25, 0.25),
                (0.75, 0.75),
                (0.25, 0.75),
                (0.75, 0.25),
            ] {
                for sign in [-1., 1.] {
                    let mut ray = [0.; 3];
                    ray[axis] = sign;
                    let mut start = lo;
                    start[(axis + 1) % 3] += u * size;
                    start[(axis + 2) % 3] += v * size;
                    let upper = (lo[axis] + size * 1.0001).next_up();
                    let lower = (lo[axis] - size * 0.0001).next_down();
                    start[axis] = if sign < 0. { upper } else { lower };
                    let end = if sign < 0. { lower } else { upper };
                    for _ in 0..4 {
                        let Some((hit, material)) =
                            self.trace_probe_surface(start, ray, (end - start[axis]) * sign)
                        else {
                            break;
                        };
                        start[axis] += sign * hit.distance;
                        let p = start;
                        start[axis] = if sign < 0. {
                            start[axis].next_down()
                        } else {
                            start[axis].next_up()
                        };
                        let receiver = receivers.get(material).copied().unwrap_or(false);
                        if hit.backface && !receiver {
                            continue;
                        }
                        let local: Vec3 = std::array::from_fn(|a| (p[a] - lo[a]) / size);
                        if local.iter().all(|v| (0.0..=1.0).contains(v))
                            && visit(p, hit.normal, local, receiver)
                        {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BakeBackend, Material, ProbeSettings, Triangle};

    fn panel(from: [f32; 2], to: [f32; 2], y: f32, underside: bool) -> [Triangle; 2] {
        let [x, z] = from;
        let [xx, zz] = to;
        let quad = [[x, y, z], [x, y, zz], [xx, y, zz], [xx, y, z]];
        [[0, 1, 2], [0, 2, 3]].map(|mut ids| {
            if underside {
                ids.swap(1, 2);
            }
            Triangle {
                positions: ids.map(|i| quad[i]),
                material: 0,
                uv: [[0.; 2]; 3],
                uv1: [[0.; 2]; 3],
            }
        })
    }

    #[test]
    fn open_ground_stays_coarse_while_sheltered_receivers_refine() {
        let mut tris = panel([-8., -8.], [8., 8.], 0., false).to_vec();
        tris.extend(panel([1., -2.], [4., 2.], 0.9, true));
        let scene = BakeScene::new(
            tris,
            vec![Material {
                diffuse: [0.; 3],
                ..Default::default()
            }],
            vec![],
        )
        .unwrap();
        let sky = Lighting::uniform_sky([1.; 3]);
        let dark = Lighting::uniform_sky([0.; 3]);
        // At the edge of the low roof the visible ground and the
        // corner interpolation disagree at its edge. Check the second scenario.
        assert!(!scene.probe_cell_needs_detail(
            [-6., 0., -1.],
            1.,
            &[dark, sky],
            &[],
            false,
            crate::ProbeShOrder::L2
        ));
        assert!(scene.probe_cell_needs_detail(
            [0.75, 0., -0.5],
            1.,
            &[dark, sky],
            &[],
            false,
            crate::ProbeShOrder::L2
        ));
        assert!(!scene.probe_cell_needs_detail(
            [0.75, 0., -0.5],
            1.,
            &[dark; 16],
            &[true],
            true,
            crate::ProbeShOrder::L2
        ));
        let atlas = scene
            .bake_probes(
                [dark, sky],
                ProbeSettings {
                    backend: BakeBackend::Cpu,
                    spacing: 0.3,
                    max_depth: 6,
                    rays_per_probe: 32,
                    ..Default::default()
                },
            )
            .unwrap();
        let read = |texel, c| {
            let offset: usize = (texel * 4 + c) * 4;
            f32::from_le_bytes(atlas.rgba32f()[offset..offset + 4].try_into().unwrap())
        };
        let width_at = |p: Vec3| {
            let mut lo: Vec3 = std::array::from_fn(|a| read(0, a));
            let mut width = read(0, 3);
            let mut node = 0;
            loop {
                let first = read(4 + 3 * node, 0) as usize;
                if first == 0 {
                    return width;
                }
                width *= 0.5;
                node = first;
                for a in 0..3 {
                    if p[a] >= lo[a] + width {
                        lo[a] += width;
                        node += 1 << a;
                    }
                }
            }
        };
        let flat = width_at([-5., 0.04, 0.]);
        let edge = (0..12)
            .map(|n| width_at([0.6 + n as f32 * 0.12, 0.04, 0.]))
            .fold(f32::INFINITY, f32::min);
        assert!(edge < flat, "sheltered edge {edge}, open ground {flat}");
    }
}
