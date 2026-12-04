mod refinement;
use super::geometry::{Island, interpolate};
use super::packing::{Size, area_layout, pack};
use super::subdivision::Cut;
use crate::{Result, SurfaceSample};
use glam::{Vec2, Vec3};
pub(super) use refinement::refine_layout;
pub(super) use refinement::seam_loss;
use sashiko_lighting_bake::OpaqueSurfaceKernel;

pub(super) fn trace(
    kernel: &mut OpaqueSurfaceKernel,
    points: &[SurfaceSample],
    spp: u32,
    seed: u32,
) -> Result<Vec<Vec3>> {
    let mut out = Vec::with_capacity(points.len());
    for chunk in points.chunks(512) {
        for pair in kernel.sample_with_parameters(chunk, [spp, seed])? {
            let [r, g, b, _] = pair[1];
            let value = Vec3::new(r, g, b);
            if !value.is_finite() {
                return Err("nonfinite indirect light".into());
            }
            out.push(value);
        }
    }
    Ok(out)
}

pub(super) type Sampler<'a> = dyn FnMut(&[SurfaceSample], u32, u32) -> Result<Vec<Vec3>> + 'a;

struct Probe {
    mesh: usize,
    source: usize,
    bary: Vec3,
    weight: f64,
    value: [Vec3; 2],
}
pub(super) struct Probes(Vec<Probe>);
fn radical(i: u32) -> f32 {
    (i.reverse_bits() as f64 / 4294967296.) as f32
}

fn paired(
    sample: &mut Sampler<'_>,
    points: &[SurfaceSample],
    samples: u32,
    seed: u32,
) -> Result<Vec<[Vec3; 2]>> {
    let spp = samples.min(256);
    let a = sample(points, spp, seed)?;
    let b = sample(points, spp, seed + 1)?;
    let mut pairs: Vec<_> = a.into_iter().zip(b).map(|(a, b)| [a, b]).collect();
    let uncertain: Vec<_> = pairs
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            (p[0] - p[1]).abs().max_element() > 0.005 + 0.15 * (p[0] + p[1]).max_element()
        })
        .map(|(i, _)| i)
        .collect();
    if !uncertain.is_empty() && samples > spp {
        let extra = (samples - spp).min(spp * 3);
        let points: Vec<_> = uncertain.iter().map(|&i| points[i]).collect();
        for stream in [0, 1] {
            let more = sample(&points, extra, seed + 2 + stream as u32)?;
            for (&id, v) in uncertain.iter().zip(more) {
                pairs[id][stream] = pairs[id][stream].lerp(v, extra as f32 / (spp + extra) as f32);
            }
        }
    }
    Ok(pairs)
}

impl Probes {
    pub fn new(charts: &[Island], sample: &mut Sampler<'_>, page: Size, spp: u32) -> Result<Self> {
        let total = charts.iter().map(|c| c.area).sum::<f32>();
        let mut points = Vec::new();
        let mut probes = Vec::new();
        for chart in charts {
            for f in &chart.faces {
                let count = ((page[0] * page[1]).min(262144) as f32 * f.area / total * 0.5)
                    .ceil()
                    .clamp(3., 8192.) as u32;
                for i in 0..count {
                    let u = ((i as f32 + 0.5) / count as f32).sqrt();
                    let v = (radical(i) + 0.381966).fract();
                    let bary = Vec3::new(1. - u, u * (1. - v), u * v);
                    points.push(f.at(bary));
                    probes.push(Probe {
                        mesh: f.mesh,
                        source: f.source,
                        bary,
                        weight: f64::from(f.area) / f64::from(count),
                        value: [Vec3::ZERO; 2],
                    });
                }
            }
        }
        for (p, value) in probes.iter_mut().zip(paired(sample, &points, spp, 11)?) {
            p.value = value;
        }
        Ok(Self(probes))
    }
}

#[derive(Clone, Copy)]
struct Local {
    uv: Vec2,
    id: usize,
}
fn localize(charts: &[Island], probes: &Probes) -> Result<Vec<Vec<Local>>> {
    let mut by_face = std::collections::HashMap::new();
    for (i, c) in charts.iter().enumerate() {
        for f in &c.faces {
            by_face
                .entry((f.mesh, f.source))
                .or_insert_with(Vec::new)
                .push((i, f));
        }
    }
    let mut local = vec![Vec::new(); charts.len()];
    for (id, p) in probes.0.iter().enumerate() {
        let mut best = None;
        for &(i, f) in &by_face[&(p.mesh, p.source)] {
            let [a, b, c] = f.bary.map(|b| Vec2::new(b.y, b.z));
            let q = Vec2::new(p.bary.y, p.bary.z) - a;
            let det = (b - a).perp_dot(c - a);
            let y = q.perp_dot(c - a) / det;
            let z = (b - a).perp_dot(q) / det;
            let bary = Vec3::new(1. - y - z, y, z);
            if best.is_none_or(|(score, _, _)| bary.min_element() > score) {
                best = Some((bary.min_element(), i, interpolate(f.uv, bary)));
            }
        }
        let (score, i, uv) = best.ok_or("missing source triangle mapping")?;
        if score < -1e-4 {
            return Err("incomplete chart subdivision".into());
        }
        local[i].push(Local { uv, id });
    }
    Ok(local)
}

pub(super) struct Footprint {
    pub(super) cells: [usize; 4],
    frac: Vec2,
}
impl Footprint {
    pub(super) fn new(size: Size, uv: Vec2) -> Self {
        let [w, h] = size;
        let xy = (uv * Vec2::new(w as f32, h as f32) - Vec2::splat(0.5))
            .clamp(Vec2::ZERO, Vec2::new((w - 1) as f32, (h - 1) as f32));
        let x = xy.x as usize;
        let y = xy.y as usize;
        let x1 = (x + 1).min(w - 1);
        let y1 = (y + 1).min(h - 1);
        Self {
            cells: [y * w + x, y * w + x1, y1 * w + x, y1 * w + x1],
            frac: xy.fract(),
        }
    }
    pub(super) fn interpolate(&self, values: &[[Vec3; 2]]) -> [Vec3; 2] {
        let [a, b, c, d] = self.cells.map(|i| values[i]);
        std::array::from_fn(|i| {
            a[i].lerp(b[i], self.frac.x)
                .lerp(c[i].lerp(d[i], self.frac.x), self.frac.y)
        })
    }
}

#[derive(Clone, Copy)]
struct Choice {
    size: Size,
    loss: f64,
}
impl Choice {
    fn cost(self) -> usize {
        super::packing::Footprint::new(self.size).area()
    }
}
pub(super) struct Fit {
    pub sizes: Vec<Size>,
    pub loss: f64,
    pub refine: Vec<Option<Cut>>,
    curves: Vec<Vec<Choice>>,
}

// Regression stump on area-weighted reconstruction error. Two regions can
// receive different densities without introducing three additional charts.
#[derive(Clone, Copy, Default)]
pub(super) struct ErrorBin {
    pub(super) area: f64,
    pub(super) error: f64,
}

pub(super) fn propose_cut(bins: [[ErrorBin; 4]; 2]) -> Option<Cut> {
    let mut best = None;
    let mut best_gain = 0.;
    for (axis, row) in bins.iter().enumerate() {
        let area: f64 = row.iter().map(|v| v.area).sum();
        let error: f64 = row.iter().map(|v| v.error).sum();
        let mut left = ErrorBin::default();
        for (i, v) in row[..3].iter().enumerate() {
            left.area += v.area;
            left.error += v.error;
            let right = area - left.area;
            if left.area > 0. && right > 0. {
                let contrast = left.error / left.area - (error - left.error) / right;
                let gain = left.area * right / area * contrast * contrast;
                if gain > best_gain {
                    best_gain = gain;
                    best = Some(Cut {
                        axis,
                        at: (i + 1) as f32 / 4.,
                    });
                }
            }
        }
    }
    best
}
pub(super) fn optimize(
    charts: &[Island],
    probes: &Probes,
    sample: &mut Sampler<'_>,
    page: Size,
    spp: u32,
) -> Result<Fit> {
    let base = area_layout(charts, page);
    let local = localize(charts, probes)?;
    let mut curves = vec![Vec::new(); charts.len()];
    let mut refine = vec![None; charts.len()];
    for scale in [0.5f32, 0.75, 0.875, 1., 1.25, 1.5, 2.] {
        let sizes: Vec<_> = base
            .iter()
            .map(|x| x.map(|n| (n as f32 * scale).round().clamp(1., 4094.) as usize))
            .collect();
        // Only the four grid cells used by a held-out receiver can affect its loss.
        let mut points = Vec::new();
        let mut footprints = vec![];
        for (i, c) in charts.iter().enumerate() {
            if curves[i]
                .last()
                .is_some_and(|v: &Choice| v.size == sizes[i])
            {
                continue;
            }
            let [w, h] = sizes[i];
            let mut ids = std::collections::HashMap::new();
            for l in &local[i] {
                let mut footprint = Footprint::new([w, h], l.uv);
                for k in &mut footprint.cells {
                    let cell = *k;
                    *k = *ids.entry(cell).or_insert_with(|| {
                        let id = points.len();
                        let at = Vec2::new((cell % w) as f32 + 0.5, (cell / w) as f32 + 0.5);
                        points.push(c.receiver(at / Vec2::new(w as f32, h as f32)));
                        id
                    });
                }
                footprints.push(footprint);
            }
        }
        let values = paired(sample, &points, spp, 31)?;
        let mut footprints = footprints.iter();
        for (i, c) in charts.iter().enumerate() {
            let size = sizes[i];
            if curves[i].last().is_some_and(|v| v.size == size) {
                continue;
            }
            let mut loss = 0.;
            let mut squared = 0.;
            let propose =
                size == base[i] && size.iter().product::<usize>() >= 128 && c.faces.len() <= 16;
            let mut bins = [[ErrorBin::default(); 4]; 2];
            for l in &local[i] {
                let p = &probes.0[l.id];
                let v = footprints.next().unwrap().interpolate(&values);
                // Independent streams cancel the additive Monte Carlo variance in expectation.
                let a = v[0] - p.value[0];
                let b = v[1] - p.value[1];
                let err = f64::from(a.dot(b)) * p.weight;
                loss += err;
                squared += err * err;
                if propose {
                    for (axis, row) in bins.iter_mut().enumerate() {
                        let bin = &mut row[((l.uv[axis] * 4.) as usize).min(3)];
                        bin.area += p.weight;
                        bin.error += err;
                    }
                }
            }
            if propose && loss > 1e-6 * f64::from(c.area) {
                refine[i] = propose_cut(bins);
            }
            // One standard-error allowance on the integrated probe contributions.
            // This discourages trusting an apparently cheap layout when its
            // samples disagree strongly; it is a ranking heuristic.
            let n = local[i].len() as f64;
            let scatter = if n > 1. {
                ((n * squared - loss * loss) / (n - 1.)).max(0.).sqrt()
            } else {
                0.
            };
            curves[i].push(Choice {
                size,
                loss: (loss + scatter).max(0.),
            });
        }
    }
    let score = |sizes: &[Size]| -> f64 {
        sizes
            .iter()
            .enumerate()
            .map(|(i, s)| curves[i].iter().find(|c| c.size == *s).unwrap().loss)
            .sum()
    };
    let mut best_loss = score(&base);
    let mut best_sizes = base;
    // Minimize measured error + lambda * occupied texels. Repack every trial,
    // retaining the best feasible layout, including the geometric control.
    let candidate = |lambda: f64| -> Vec<Size> {
        curves
            .iter()
            .map(|choices| {
                choices
                    .iter()
                    .min_by(|a, b| {
                        (a.loss + lambda * a.cost() as f64)
                            .total_cmp(&(b.loss + lambda * b.cost() as f64))
                            .then(a.cost().cmp(&b.cost()))
                    })
                    .unwrap()
                    .size
            })
            .collect()
    };
    let mut low = 0.;
    let mut high = curves
        .iter()
        .flatten()
        .map(|c| c.loss)
        .fold(1e-12, f64::max);
    for step in 0..40 {
        let mid = if step == 0 { 0. } else { (low + high) * 0.5 };
        let sizes = candidate(mid);
        if pack(&sizes, page).is_some() {
            let loss = score(&sizes);
            // A flat chart can be reduced without changing the measured loss.
            // Prefer that feasible layout when both reconstruct equally well.
            let area = |sizes: &[Size]| -> usize {
                sizes
                    .iter()
                    .map(|&s| super::packing::Footprint::new(s).area())
                    .sum()
            };
            if loss < best_loss || (loss == best_loss && area(&sizes) < area(&best_sizes)) {
                best_loss = loss;
                best_sizes = sizes;
            }
            high = mid;
            if mid == 0. {
                break;
            }
        } else {
            low = mid;
        }
    }
    Ok(Fit {
        sizes: best_sizes,
        loss: best_loss,
        refine,
        curves,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Mesh,
        budget::{geometry::charts, subdivision::subdivide},
    };

    #[test]
    fn held_out_signal_guides_density_and_subdivision() {
        for rotated in [false, true] {
            let make = |offset: f32| {
                let point = |x: f32, y: f32| {
                    if rotated {
                        [y, offset + x, 0.]
                    } else {
                        [offset + x, 0., y]
                    }
                };
                let [a, b, c, d] = [point(0., 0.), point(1., 0.), point(1., 1.), point(0., 1.)];
                let mut triangles = vec![[a, b, c], [a, c, d]];
                if rotated {
                    triangles.reverse();
                }
                Mesh {
                    triangles,
                    diffuse: [0.5; 3],
                    emission: [0.; 3],
                }
            };
            let islands = charts(&[make(0.), make(2.)]).unwrap();
            // Leave room for the additional padded chart in the split case.
            let page = [64, 64];
            for flat in [true, false] {
                let mut sample = |p: &[SurfaceSample], _, _| {
                    Ok(p.iter()
                        .map(|p| {
                            let [a, b, c] = p.position;
                            let (x, y) = if rotated { (b, a) } else { (a, c) };
                            let feature = if !flat && x < 0.48 && y < 0.48 {
                                (21. * x).sin() * (17. * y).sin()
                            } else {
                                0.
                            };
                            Vec3::splat(1. + feature)
                        })
                        .collect())
                };
                let probes = Probes::new(&islands, &mut sample, page, 32).unwrap();
                let fit = optimize(&islands, &probes, &mut sample, page, 32).unwrap();
                if flat {
                    assert!(fit.refine.iter().all(Option::is_none));
                    assert_eq!(fit.loss, 0.);
                } else {
                    assert!(fit.refine[0].is_some() && fit.refine[1].is_none());
                    assert!(fit.sizes[0].iter().product::<usize>() > fit.sizes[1].iter().product());
                    let split = subdivide(&islands, &fit.refine).unwrap();
                    let refined = optimize(&split.charts, &probes, &mut sample, page, 32).unwrap();
                    assert!(
                        refined.loss < fit.loss,
                        "local refinement should improve reconstruction"
                    );
                    let mut selected = islands.clone();
                    let layout =
                        refine_layout(&mut selected, &probes, &mut sample, page, 32).unwrap();
                    assert_eq!(layout.len(), 3, "retain a beneficial binary cut");
                }
            }
        }
    }
}
