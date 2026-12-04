use super::{Fit, Probes, Sampler, Size, optimize, pack, paired};
use crate::{
    Result,
    budget::{
        extrapolate,
        geometry::{Island, key},
        subdivision::{Subdivision, subdivide},
    },
};
use glam::{Vec2, Vec3};
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Side {
    chart: usize,
    uv: [Vec2; 2],
    normal: Vec3,
}

struct SeamPoint {
    parent: usize,
    sides: [(usize, Vec2); 2],
    area: f64,
}

fn seam_points(split: &Subdivision, sizes: &[Size]) -> Vec<SeamPoint> {
    let mut points = Vec::new();
    for (parent, children) in split.children.iter().enumerate() {
        if children.len() < 2 {
            continue;
        }
        let mut edges = HashMap::<_, Side>::new();
        for chart in children.clone() {
            for face in &split.charts[chart].faces {
                for i in 0..3 {
                    let j = (i + 1) % 3;
                    let (a, b) = if key(face.world[i]) < key(face.world[j]) {
                        (i, j)
                    } else {
                        (j, i)
                    };
                    let edge = [key(face.world[a]), key(face.world[b])];
                    let side = Side {
                        chart,
                        uv: [face.uv[a], face.uv[b]],
                        normal: face.normal,
                    };
                    let Some(other) = edges.remove(&edge) else {
                        edges.insert(edge, side);
                        continue;
                    };
                    // At a hard normal break indirect irradiance may actually jump.
                    if other.chart == chart || !other.normal.abs_diff_eq(side.normal, 1e-5) {
                        continue;
                    }
                    let sides = [other, side];
                    let length = face.world[a].distance(face.world[b]);
                    let spans = sides.map(|s| {
                        let dims = Vec2::from_array(sizes[s.chart].map(|n| n as f32));
                        ((s.uv[1] - s.uv[0]) * dims).length()
                    });
                    let count = spans[0].max(spans[1]).ceil().max(1.) as usize;
                    // Integrate the squared jump over a one-texel-wide surface strip.
                    // area / allocated texels estimates the squared world texel width.
                    let width = sides.map(|s| {
                        (split.charts[s.chart].area
                            / sizes[s.chart].iter().product::<usize>() as f32)
                            .sqrt()
                    });
                    let area = f64::from(length * (width[0] + width[1]) * 0.5) / count as f64;
                    for n in 0..count {
                        let t = (n as f32 + 0.5) / count as f32;
                        points.push(SeamPoint {
                            parent,
                            sides: sides.map(|s| (s.chart, s.uv[0].lerp(s.uv[1], t))),
                            area,
                        });
                    }
                }
            }
        }
    }
    points
}

// The bilinear taps at the edge use the same separable limited slopes as the
// delivered atlas. Read only the interior cells that these taps depend on.
fn tap(i: isize, n: usize, mut read: impl FnMut(usize) -> Vec3) -> Vec3 {
    if (0..n as isize).contains(&i) {
        return read(i as usize);
    }
    let from_edge = |offset| if i < 0 { offset } else { n - 1 - offset };
    let edge = read(from_edge(0));
    if n < 3 {
        edge
    } else {
        extrapolate(edge, read(from_edge(1)), read(from_edge(2)))
    }
}

fn reconstruct(uv: Vec2, [w, h]: Size, mut read: impl FnMut(usize) -> Vec3) -> Vec3 {
    let xy = uv.clamp(Vec2::ZERO, Vec2::ONE) * Vec2::new(w as f32, h as f32) - 0.5;
    let base = xy.floor();
    let frac = xy - base;
    let (x, y) = (base.x as isize, base.y as isize);
    let mut pixel = |x, y| tap(y, h, |row| tap(x, w, |col| read(row * w + col)));
    let top = pixel(x, y).lerp(pixel(x + 1, y), frac.x);
    let bottom = pixel(x, y + 1).lerp(pixel(x + 1, y + 1), frac.x);
    top.lerp(bottom, frac.y)
}

pub(in crate::budget) fn seam_loss(
    split: &Subdivision,
    sizes: &[Size],
    sample: &mut Sampler<'_>,
    spp: u32,
) -> Result<Vec<f64>> {
    let seams = seam_points(split, sizes);
    let mut loss = vec![0.; split.children.len()];
    if seams.is_empty() {
        return Ok(loss);
    }
    let mut indices = HashMap::new();
    let mut points = Vec::new();
    for seam in &seams {
        for (chart, uv) in seam.sides {
            let [w, h] = sizes[chart];
            reconstruct(uv, sizes[chart], |cell| {
                indices.entry((chart, cell)).or_insert_with(|| {
                    let id = points.len();
                    let at = Vec2::new((cell % w) as f32 + 0.5, (cell / w) as f32 + 0.5);
                    points.push(split.charts[chart].receiver(at / Vec2::new(w as f32, h as f32)));
                    id
                });
                Vec3::ZERO
            });
        }
    }
    let values = paired(sample, &points, spp, 71)?;
    for seam in seams {
        let [a, b] = seam.sides.map(|(chart, uv)| {
            reconstruct(uv, sizes[chart], |cell| {
                let [a, b] = values[indices[&(chart, cell)]];
                (a + b) * 0.5
            })
        });
        loss[seam.parent] += f64::from(a.distance_squared(b)) * seam.area;
    }
    Ok(loss)
}

impl Fit {
    fn choice(&self, i: usize) -> super::Choice {
        *self.curves[i]
            .iter()
            .find(|c| c.size == self.sizes[i])
            .unwrap()
    }
}

pub(in crate::budget) fn refine_layout(
    charts: &mut Vec<Island>,
    probes: &Probes,
    sample: &mut Sampler<'_>,
    page: Size,
    spp: u32,
) -> Result<Vec<Size>> {
    let original = optimize(charts, probes, sample, page, spp)?;
    let mut cuts = original.refine.clone();
    while cuts.iter().any(Option::is_some) {
        let Some(split) = subdivide(charts, &cuts) else {
            break;
        };
        if pack(&vec![[1, 1]; split.charts.len()], page).is_none() {
            break;
        }
        let candidate = optimize(&split.charts, probes, sample, page, spp)?;
        let seam = seam_loss(&split, &candidate.sizes, sample, spp)?;
        let mut rejected = false;
        for (i, children) in split.children.iter().enumerate() {
            if cuts[i].is_none() {
                continue;
            }
            let cost: usize = children.clone().map(|j| candidate.choice(j).cost()).sum();
            let loss: f64 = children.clone().map(|j| candidate.choice(j).loss).sum();
            // Compare this parent against its best intact alternative at the
            // children's padded cost; another parent's improvement cannot pay for its seam.
            let intact = original.curves[i]
                .iter()
                .filter(|c| c.cost() <= cost)
                .map(|c| c.loss)
                .reduce(f64::min)
                .unwrap_or(original.choice(i).loss);
            if children.len() < 2 || loss + seam[i] >= intact {
                cuts[i] = None;
                rejected = true;
            }
        }
        if rejected {
            // Repacking may change which sizes remain affordable for the survivors.
            continue;
        }
        if candidate.loss + seam.iter().sum::<f64>() < original.loss {
            let Some(origins) = pack(&candidate.sizes, page) else {
                break;
            };
            let to_vec = |s: Size| Vec2::from_array(s.map(|n| n as f32));
            if !split
                .charts
                .iter()
                .zip(origins)
                .zip(&candidate.sizes)
                .all(|((c, o), &s)| {
                    c.faces.iter().all(|f| {
                        f.atlas_uv(to_vec(o), to_vec(s), to_vec(page), false)
                            .is_some()
                    })
                })
            {
                break;
            }
            *charts = split.charts;
            return Ok(candidate.sizes);
        }
        break;
    }
    Ok(original.sizes)
}
