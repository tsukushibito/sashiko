use super::{Island, Result, SCALES, Size, dimensions, search, subdivision::Cut};
use crate::{SurfaceSample, budget::geometry::interpolate};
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
}

fn sites(chart: &Island, density: f32, jobs: &mut Vec<SurfaceSample>) -> Vec<Site> {
    let count = ((chart.area * density * density / 32.).ceil() as usize).clamp(4, 32);
    let mut sites = Vec::with_capacity(2 * count);
    // Stratify uniformly in surface area. Interlaced offsets put the check
    // locations on different points, including on single-triangle charts.
    let mut face = 0;
    let mut end = f64::from(chart.faces[0].area);
    for i in 0..2 * count {
        let along = (i as f64 + 0.5) / (2 * count) as f64 * f64::from(chart.area);
        while end < along && face + 1 < chart.faces.len() {
            face += 1;
            end += f64::from(chart.faces[face].area);
        }
        let f = &chart.faces[face];
        let u = ((i as f64 + 0.5) * 0.7548776662466927).fract().sqrt() as f32;
        let v = ((i as f64 + 0.5) * 0.5698402909980532).fract() as f32;
        let b = Vec3::new(1. - u, u * (1. - v), u * v);
        sites.push(Site {
            uv: interpolate(f.uv, b),
            reference: jobs.len(),
            holdout: i % 2,
        });
        jobs.push(f.at(b));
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
    sample: &mut search::Sampler<'_>,
) -> Result<Vec<Measure>> {
    let mut measures = Vec::with_capacity(charts.len());
    for batch in charts.chunks(64) {
        let mut jobs = Vec::new();
        let mut records = Vec::new();
        for chart in batch {
            let sites = sites(chart, density, &mut jobs);
            let mut grids: Vec<Grid> = Vec::new();
            let lookup = SCALES.map(|scale| {
                let size = dimensions(chart, density * scale).0;
                if let Some(i) = grids.iter().position(|g| g.size == size) {
                    return i;
                }
                grids.push(grid(chart, size, &sites, &mut jobs));
                grids.len() - 1
            });
            records.push((sites, grids, lookup));
        }
        let paths = samples.min(128);
        let a = sample(&jobs, paths, 811)?;
        let b = sample(&jobs, paths, 1543)?;
        let values: Vec<_> = a.into_iter().zip(b).map(|(a, b)| [a, b]).collect();
        for (sites, grids, lookup) in records {
            let n = sites.len() as f64;
            let mean = sites
                .iter()
                .map(|s| {
                    let [a, b] = values[s.reference];
                    f64::from((a + b).element_sum()) / 6.
                })
                .sum::<f64>()
                / n;
            let mut m = Measure {
                mean,
                ..Default::default()
            };
            for (level, idx) in lookup.into_iter().enumerate() {
                let mut bins = [[search::ErrorBin::default(); 4]; 2];
                for (s, tap) in sites.iter().zip(&grids[idx].taps) {
                    let [a, b] = tap.interpolate(&values);
                    let [x, y] = values[s.reference];
                    // Independent residuals cancel additive tracing noise in expectation.
                    let error = (a - x).as_dvec3().dot((b - y).as_dvec3());
                    m.loss[level][s.holdout] += 2. * error / n;
                    if level == 0 && s.holdout == 0 {
                        for (axis, row) in bins.iter_mut().enumerate() {
                            let bin = &mut row[((s.uv[axis] * 4.) as usize).min(3)];
                            bin.area += 1.;
                            bin.error += error;
                        }
                    }
                }
                m.loss[level] = m.loss[level].map(|v| v.max(0.));
                if level == 0 {
                    m.cut = search::propose_cut(bins);
                }
            }
            measures.push(m);
        }
    }
    Ok(measures)
}
