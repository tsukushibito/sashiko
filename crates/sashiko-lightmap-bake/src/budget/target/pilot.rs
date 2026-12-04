use super::{
    ExtraSites, Island, LightingSampler, Result, SCALES, Size, SurfaceCriteria, dimensions, search,
    subdivision::Cut,
};
use crate::{
    SurfaceSample,
    budget::geometry::{Face, interpolate, key},
};
use glam::{Vec2, Vec3};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Measure {
    pub mean: f64,
    // Mean squared RGB reconstruction residual, for training and held-out sites.
    loss: [[f64; 2]; 6],
    pub cut: Option<Cut>,
}
impl Measure {
    pub fn loss(&self, level: usize) -> f64 {
        self.loss[level][0].max(self.loss[level][1])
    }
    pub fn meets(&self, level: usize, target: f32, floor: f64) -> bool {
        self.loss(level) <= 3. * (f64::from(target) * self.mean.max(floor)).powi(2)
    }
    pub fn level(&self, target: f32, floor: f64) -> usize {
        (0..6).find(|&i| self.meets(i, target, floor)).unwrap_or(5)
    }
}

struct Site {
    uv: Vec2,
    reference: usize,
    holdout: usize,
    neighbor: Option<(Vec2, SurfaceSample)>,
}

// Include both smooth vertex normals and folds between flat-shaded faces.
fn normal_weights(chart: &Island) -> Vec<f64> {
    let mut incident = HashMap::<_, Vec3>::new();
    for face in &chart.faces {
        for corner in face.world {
            *incident.entry(key(corner)).or_default() += face.normal;
        }
    }
    let weight = |face: &Face| {
        let normals = [Vec3::X, Vec3::Y, Vec3::Z].map(|b| Vec3::from(face.at(b).normal));
        let variation = (0..3)
            .map(|i| {
                let neighbor = incident[&key(face.world[i])].normalize_or(face.normal);
                normals[i]
                    .distance(normals[(i + 1) % 3])
                    .max(face.normal.distance(neighbor))
            })
            .fold(0., f32::max);
        f64::from(face.area * (1. + 4. * variation))
    };
    chart.faces.iter().map(weight).collect()
}

fn sites(
    chart: &Island,
    density: f32,
    criteria: SurfaceCriteria,
    jobs: &mut Vec<SurfaceSample>,
) -> Vec<Site> {
    let count = ((chart.area * density * density / 32.).ceil() as usize).clamp(4, 32);
    let mut sites = Vec::with_capacity(2 * count);
    for pass in 0..=usize::from(criteria.extra_sites != ExtraSites::None) {
        let weights = (pass == 1 && criteria.extra_sites == ExtraSites::NormalVariation)
            .then(|| normal_weights(chart));
        let weight = |i: usize| {
            weights
                .as_ref()
                .map_or_else(|| f64::from(chart.faces[i].area), |w| w[i])
        };
        let total = if pass == 0 {
            f64::from(chart.area)
        } else {
            (0..chart.faces.len()).map(weight).sum()
        };
        let mut face = 0;
        let mut end = weight(0);
        for i in 0..2 * count {
            let offset = if pass == 0 { 0.5 } else { 0.25 };
            let along = (i as f64 + offset) / (2 * count) as f64 * total;
            while end < along && face + 1 < chart.faces.len() {
                face += 1;
                end += weight(face);
            }
            let f = &chart.faces[face];
            let sequence = (i + pass * 2 * count) as f64 + 0.5 + f64::from(criteria.seed_offset);
            let u = (sequence * 0.7548776662466927).fract().sqrt() as f32;
            let v = (sequence * 0.5698402909980532).fract() as f32;
            let b = Vec3::new(1. - u, u * (1. - v), u * v);
            let point = f.at(b);
            let neighbor = (criteria.contrast_weight > 0.).then(|| {
                // Move one nominal texel towards a vertex, staying on the same source face.
                let vertex = i % 3;
                let distance = Vec3::from(point.position).distance(f.world[vertex]);
                let q = b.lerp(
                    [Vec3::X, Vec3::Y, Vec3::Z][vertex],
                    (1. / (density * distance)).min(0.5),
                );
                (interpolate(f.uv, q), f.at(q))
            });
            sites.push(Site {
                uv: interpolate(f.uv, b),
                reference: jobs.len(),
                holdout: i % 2,
                neighbor,
            });
            jobs.push(point);
        }
    }
    sites
}

struct Grid {
    size: Size,
    taps: Vec<search::Footprint>,
}
fn grid(chart: &Island, size: Size, sites: &[Site], jobs: &mut Vec<SurfaceSample>) -> Grid {
    let [w, h] = size;
    let mut ids = HashMap::new();
    let taps = sites
        .iter()
        .map(|s| {
            let mut tap = search::Footprint::new(size, s.uv);
            for cell in &mut tap.cells {
                *cell = *ids.entry(*cell).or_insert_with(|| {
                    let p = Vec2::new((*cell % w) as f32 + 0.5, (*cell / w) as f32 + 0.5);
                    let id = jobs.len();
                    jobs.push(chart.receiver(p / Vec2::new(w as f32, h as f32)));
                    id
                });
            }
            tap
        })
        .collect();
    Grid { size, taps }
}

pub(super) fn measure(
    charts: &[Island],
    density: f32,
    samples: u32,
    criteria: SurfaceCriteria,
    sample: &mut LightingSampler<'_>,
) -> Result<Vec<Measure>> {
    let mut measures = Vec::with_capacity(charts.len());
    for batch in charts.chunks(64) {
        let mut jobs = Vec::new();
        let mut records = Vec::new();
        for chart in batch {
            let mut sites = sites(chart, density, criteria, &mut jobs);
            let anchors = sites.len();
            for i in 0..anchors {
                if let Some((uv, point)) = sites[i].neighbor {
                    sites.push(Site {
                        uv,
                        reference: jobs.len(),
                        holdout: sites[i].holdout,
                        neighbor: None,
                    });
                    jobs.push(point);
                }
            }
            let mut grids: Vec<Grid> = Vec::new();
            let lookup = SCALES.map(|scale| {
                let size = dimensions(chart, density * scale).0;
                if let Some(i) = grids.iter().position(|g| g.size == size) {
                    return i;
                }
                grids.push(grid(chart, size, &sites, &mut jobs));
                grids.len() - 1
            });
            records.push((sites, anchors, grids, lookup));
        }
        let paths = samples.min(128);
        let a = sample(&jobs, paths, 811u32.wrapping_add(criteria.seed_offset))?;
        let b = sample(&jobs, paths, 1543u32.wrapping_add(criteria.seed_offset))?;
        let values: Vec<Vec<_>> = (0..=usize::from(criteria.direct))
            .map(|channel| {
                a.iter()
                    .zip(&b)
                    .map(|(a, b)| [a[channel], b[channel]])
                    .collect()
            })
            .collect();
        for (sites, anchors, grids, lookup) in records {
            let n = anchors as f64;
            let mean = sites[..anchors]
                .iter()
                .map(|s| {
                    let [a, b] = values[0][s.reference];
                    f64::from((a + b).element_sum()) / 6.
                })
                .sum::<f64>()
                / n;
            let mut m = Measure {
                mean,
                ..Default::default()
            };
            for (level, idx) in lookup.into_iter().enumerate() {
                let taps = &grids[idx].taps;
                let mut bins = [[search::ErrorBin::default(); 4]; 2];
                for channel in &values {
                    let residual = |i: usize| {
                        let estimate = taps[i].interpolate(channel);
                        let reference = channel[sites[i].reference];
                        std::array::from_fn::<_, 2, _>(|k| (estimate[k] - reference[k]).as_dvec3())
                    };
                    let mut absolute = [0.; 2];
                    let mut contrast = [0.; 2];
                    for (i, site) in sites[..anchors].iter().enumerate() {
                        let [a, b] = residual(i);
                        // The two independent streams remove the additive variance bias
                        // from both the value and the signed neighbor-difference residual.
                        let error = a.dot(b);
                        let detail = if criteria.contrast_weight > 0. {
                            let [x, y] = residual(anchors + i);
                            (a - x).dot(b - y) * f64::from(criteria.contrast_weight).powi(2)
                        } else {
                            0.
                        };
                        absolute[site.holdout] += 2. * error / n;
                        contrast[site.holdout] += 2. * detail / n;
                        if level == 0 && site.holdout == 0 {
                            for (axis, row) in bins.iter_mut().enumerate() {
                                let bin = &mut row[((site.uv[axis] * 4.) as usize).min(3)];
                                bin.area += 1.;
                                bin.error += if criteria.contrast_weight > 0. {
                                    error.max(detail)
                                } else {
                                    error
                                };
                            }
                        }
                    }
                    for k in 0..2 {
                        m.loss[level][k] = m.loss[level][k].max(absolute[k]).max(contrast[k]);
                    }
                }
                if level == 0 {
                    m.cut = search::propose_cut(bins);
                }
            }
            measures.push(m);
        }
    }
    Ok(measures)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mesh, budget::geometry::charts};

    #[test]
    fn equal_count_extra_sites_move_toward_a_fold() {
        let vertices = |x: f32, z: f32| [[x, 0., 0.], [x + 1., 0., 0.], [x, 1., z]];
        let mut island = charts(&[Mesh {
            triangles: vec![vertices(0., 0.)],
            diffuse: [1.; 3],
            emission: [0.; 3],
        }])
        .unwrap()
        .remove(0);
        let original = island.faces[0].clone();
        // Two equal-area receivers, with a separate tilted face sharing a corner
        // of the first. The remote receiver retains its original area weight.
        let mut remote = original.clone();
        remote.world = remote.world.map(|p| p + Vec3::X * 4.);
        let mut tilted = original.clone();
        tilted.world = tilted.world.map(|p| Vec3::new(-p.x, 0., p.y));
        tilted.normal = Vec3::Y;
        tilted.source_normals = [Vec3::Y; 3];
        island.faces.extend([remote, tilted]);
        island.area *= 3.;
        let weights = normal_weights(&island);
        assert!(weights[0] > weights[1]);
        let samples = |extra_sites| {
            let mut jobs = Vec::new();
            sites(
                &island,
                32.,
                SurfaceCriteria {
                    extra_sites,
                    ..Default::default()
                },
                &mut jobs,
            );
            jobs
        };
        let uniform = samples(ExtraSites::Uniform);
        let folded = samples(ExtraSites::NormalVariation);
        assert_eq!(uniform.len(), folded.len());
        let distant = |p: &&SurfaceSample| p.position[0] >= 4.;
        assert!(folded.iter().filter(distant).count() < uniform.iter().filter(distant).count());
    }
}
