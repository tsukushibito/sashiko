pub(super) mod susuki;
use super::{GrassDesign, Plant};
use crate::{Error, Vec3, mix, unit};
use sashiko_vegetation::grass::blade::Collar;
use std::f32::consts::TAU;

pub use sashiko_vegetation::grass::blade::{Axis, Part};
#[derive(Default, Debug, PartialEq)]
pub struct GrassSkeleton {
    pub axes: Vec<Axis>,
    pub count: [usize; 2],
    pub stand: bool,
}
fn direction(a: f32) -> Vec3 {
    Vec3::new(a.sin(), 0., a.cos())
}
fn field(seed: u64, x: f32, z: f32) -> f32 {
    let smooth = |x: f32| {
        let f = x - x.floor();
        f * f * (3. - 2. * f)
    };
    let at = |i: i32, j: i32| unit(seed, ((i as u32 as u64) << 32) | j as u32 as u64);
    let row = |j| {
        let i = x.floor() as i32;
        at(i, j) * (1. - smooth(x)) + at(i + 1, j) * smooth(x)
    };
    let j = z.floor() as i32;
    row(j) * (1. - smooth(z)) + row(j + 1) * smooth(z)
}
#[derive(Clone, Copy)]
pub struct Site {
    pos: Vec3,
    seed: u64,
    species: usize,
    growth: f32,
    pressure: f32,
    along: f32,
}
pub fn distribute(d: &GrassDesign) -> Vec<Site> {
    if let Some(species) = d.single() {
        return vec![Site {
            pos: Vec3::ZERO,
            seed: d.seed,
            species,
            growth: 1.,
            pressure: 0.,
            along: 0.,
        }];
    }
    let a = &d.stand;
    let mut sites = Vec::new();
    // Jittered strata suppress coincident roots. Both species sample the same boundaries.
    // A silvergrass site is a whole tussock rather than an individual shoot.
    let tall_rate = if d.season().is_some() { 7.5 } else { 95. };
    for (species, rate) in [360., tall_rate].into_iter().enumerate() {
        let n = (a.side * (rate * a.density).sqrt()).round() as usize;
        for k in 0..n * n {
            let seed = mix(k as u64 ^ mix(d.seed) ^ ((species as u64) << 40));
            let loc =
                |i: usize, j| ((i as f32 + 0.12 + 0.76 * unit(seed, j)) / n as f32 - 0.5) * a.side;
            let (x, z) = (loc(k % n, 1), loc(k / n, 2));
            let f =
                |stream, period: f32| field(d.seed ^ stream, x / period + 3.2, z / period + 6.5);
            let edge = 0.78 * f(13, a.scale) + 0.22 * f(14, a.scale * 0.36);
            let p = (a.ratio + (edge - 0.5) * (1. - a.edge) * 6. * a.ratio.min(1. - a.ratio))
                .clamp(0., 1.);
            let along = a.direction.to_radians();
            let pressure = a.pressure_at(x, z, 0.1 * (f(17, 0.8) - 0.5));
            let patch = 0.68 * f(56, 0.45) + 0.32 * f(4, 0.19);
            let chance = if species == 0 { 1. - p } else { p };
            if unit(seed, 4) >= (chance * (1. - pressure * 0.81)) || patch < a.gaps {
                continue;
            }
            sites.push(Site {
                pos: Vec3::new(x, 0., z),
                seed,
                species,
                growth: 1. + a.variation * (f(21, a.scale) - 0.5),
                pressure,
                along,
            });
        }
    }
    sites
}
pub fn grow(d: &GrassDesign) -> Result<GrassSkeleton, Error> {
    d.validate()?;
    grow_sites(d, &distribute(d), || false)
}
pub fn grow_sites(
    d: &GrassDesign,
    sites: &[Site],
    cancel: impl Fn() -> bool,
) -> Result<GrassSkeleton, Error> {
    d.validate()?;
    // Area in the surrounding 20 cm controls the amount of occluded skylight at the base.
    let mut counts = [[0f32; 24]; 24];
    let cell = |v: f32| ((v * 5.).floor() as i32 + 12).clamp(1, 22) as usize;
    for site in sites {
        counts[cell(site.pos.z())][cell(site.pos.x())] += if site.species == 1 { 2.4 } else { 1. };
    }
    let mut g = GrassSkeleton {
        stand: d.single().is_none(),
        ..Default::default()
    };
    for &s in sites {
        if cancel() {
            return Err(Error::Cancelled);
        }
        let p = &d.plants[s.species];
        g.count[s.species] += 1;
        let (x, z) = (cell(s.pos.x()), cell(s.pos.z()));
        let neighbours = counts[z][x]
            + 0.35 * (counts[z - 1][x] + counts[z + 1][x] + counts[z][x - 1] + counts[z][x + 1]);
        let ambient = if g.stand {
            (1. - neighbours * 0.012).max(0.56)
        } else {
            1.
        };
        if let Some(season) = p.susuki {
            susuki::crown(&mut g, s, p, season, ambient);
        } else {
            shoot(&mut g, s, p, ambient);
        }
        if g.axes.len() > 175000 {
            return Err(Error::Capacity("grass density"));
        }
    }
    if g.axes.is_empty() {
        return Err(Error::Invalid("empty stand"));
    }
    Ok(g)
}
fn shoot(g: &mut GrassSkeleton, s: Site, p: &Plant, ambient: f32) {
    let cogon = s.species == 1;
    let key = mix(s.seed ^ p.seed.rotate_left(19));
    let yaw = TAU * unit(key, 0);
    let size = (0.77 + 0.4 * unit(key, 2)) * s.growth;
    let stem = |a: Vec3, b: Vec3, w: f32| Axis {
        curve: [a, (a + b) * 0.5, b],
        side: if (b - a).normalize_or_zero().y().abs() > 0.94 {
            Vec3::X
        } else {
            (b - a).cross(Vec3::Y).normalize_or_zero()
        },
        width: w,
        part: Part::Stem,
        collar: None,
        tile: if cogon { 13 } else { 5 },
        seed: key,
        root: a,
        twist: 0.,
        fold: 0.,
        stiffness: p.stiffness,
        ambient,
        plant: key,
        origin: s.pos,
        damage: 0.,
    };
    let nodes = if cogon { 1 } else { p.nodes as usize };
    let mut foot =
        s.pos - direction(yaw) * ((nodes - 1) as f32 * p.internode * size * 0.5) + Vec3::Y * 0.0009;
    for j in 0..nodes {
        let id = mix(key ^ mix(j as u64));
        if j > 0 {
            let prev = foot;
            foot += direction(yaw + 0.83 * (unit(id, 9) - 0.5)) * (p.internode * size);
            g.axes.push(stem(prev, foot, 0.0017));
        }
        let length = p.length
            * size
            * (0.45 + 0.55 * p.maturity)
            * (1. - 0.44 * s.pressure)
            * (0.76 + 0.39 * unit(id, 18));
        let axis = direction(yaw + 1.5 * (unit(id, 1) - 0.5));
        let tip = foot + (Vec3::Y + axis * 0.18 + direction(s.along) * s.pressure) * length * 0.15;
        g.axes.push(stem(foot, tip, 0.68 * p.width));
        let count = if cogon { 11 } else { 5 };
        for i in 0..count {
            let leaf = mix(id ^ mix(i as u64 + 79));
            let u = |k| unit(leaf, k);
            let age = (i as f32 + u(1)) / count as f32;
            let old = u(2) < p.straw * (0.1 + 2.2 * age.powi(3));
            let open =
                yaw + if cogon {
                    i as f32 * 2.4
                } else {
                    j as f32 * 2.13 + i as f32 * std::f32::consts::PI
                } + (u(3) - 0.5) * 1.06;
            let out = (direction(open) * (1. - 0.9 * s.pressure) + direction(s.along) * s.pressure)
                .normalize_or_zero();
            let rise = if old { 0.28 } else { 1. - 0.55 * age * age };
            let l = length * (0.67 + 0.52 * u(4)) * if old { 0.58 } else { 1. };
            let base = foot + (tip - foot) * (1. - age);
            let lean = (0.16 + age * (0.64 + 0.44 * u(5)) + s.pressure * 0.66).min(1.);
            let bend = (p.arch * (0.38 + age) * rise
                + 0.36 * age
                + 0.7 * s.pressure
                + if old { 0.55 } else { 0. })
            .min(0.99);
            let end =
                base + (out * lean + Vec3::Y * (1. - bend + 0.19 * (u(22) - 0.5)).max(0.015)) * l;
            let side = Vec3::Y.cross(out);
            let ctrl = base
                + (out * lean * (0.035 + u(8) * 0.26)
                    + Vec3::Y * (rise * 0.78 * (1. - s.pressure * 0.77))
                    + side * ((u(7) - 0.5) * 0.14))
                    * l;
            let tile = if old {
                5 + (u(6) * 2.) as u8
            } else if age < 0.14 {
                0
            } else if age > 0.76 {
                4
            } else {
                1 + (u(6) * 3.) as u8
            };
            g.axes.push(Axis {
                curve: [base, ctrl, end],
                root: foot,
                side,
                part: Part::Leaf,
                collar: Some(Collar {
                    tip,
                    diameter: 0.68 * p.width,
                    ring: (count - i) as u8,
                    sector: ((out.z().atan2(out.x()) * (6. / TAU)).round() as i32).rem_euclid(6)
                        as u8,
                }),
                width: p.width * (0.72 + 0.46 * u(10)),
                twist: p.twist * (u(11) - 0.5) * 4.,
                fold: p.fold * (0.5 + 0.75 * u(12)),
                tile: tile + 8 * s.species as u8,
                seed: leaf,
                stiffness: p.stiffness,
                ambient,
                plant: key,
                origin: s.pos,
                damage: p.injury * age * u(14),
            });
        }
        if cogon && p.bloom > 0. && (!g.stand || unit(id, 13) < p.bloom) {
            let loft = p.loft * (0.60 + 0.40 * unit(id, 31));
            // A mature, open head weighs on a flexible stalk. Some of
            // the earlier, shorter shoots barely clear the upper leaves.
            let bow = loft * (0.37 + 0.63 * unit(id, 76));
            let top = foot
                + Vec3::Y * length * (1.14 + loft * (0.36 * unit(id, 73) - 0.16))
                + axis * (length * (0.16 + bow * 0.3));
            let mut stalk = stem(foot, top, 0.0021);
            stalk.curve[1] = stalk.curve[1] - axis * (length * bow * 0.21);
            stalk.tile = 11;
            stalk.part = Part::Culm;
            g.axes.push(stalk);
            let end = top
                + (Vec3::Y * (1. - 0.24 * bow) + axis * (0.22 + 0.82 * bow))
                    * (p.plume * size * (1. + loft * (unit(id, 75) - 0.55) * 0.42));
            let mut spike = stem(top, end, 0.003);
            if loft > 0. {
                spike.curve[1] += (Vec3::Y * 0.09 - axis * 0.21) * (p.plume * size * bow);
                // Avoid four identical edge-on spines on rotated tiles.
                spike.side = direction(yaw + unit(id, 34) * 1.9);
                spike.twist = loft * (0.31 + unit(id, 35) * 0.82);
            }
            spike.root = foot;
            spike.tile = 15;
            spike.part = Part::Silk;
            g.axes.push(spike);
            let n = if g.stand {
                (49. + p.silk * 119.) as u64
            } else {
                (64. + p.silk * 180.) as u64
            };
            for k in 0..n {
                let frac = k as f32 / n as f32;
                let origin = top
                    + (end - top) * frac
                    + (spike.curve[1] - (top + end) * 0.5) * (2. * frac * (1. - frac));
                let dir = direction(yaw + k as f32 * 2.4 + unit(id, k + 103) * 0.7);
                let r = (0.004 + 0.010 * unit(id, k))
                    * (1. + loft * 0.45)
                    * (0.35 + 0.65 * (frac * std::f32::consts::PI).sin().sqrt());
                // The silky hairs follow the bent rachis, not world up.
                // Spread the attachments around the shaft then curve up
                // into a narrow tuft. Keep each hair rooted on the axis.
                let tangent = (spike.curve[1] - top) * (1. - frac) + (end - spike.curve[1]) * frac;
                let along = tangent.normalize_or_zero();
                let radial = (dir - along * along.dot(dir)).normalize_or_zero();
                let side = dir + (radial - dir) * loft;
                let lift = Vec3::Y + (along - Vec3::Y) * loft;
                let b = origin + (side + lift * (1.35 + 1.8 * unit(id, k + 200))) * r;
                let mut silk = spike;
                silk.curve = [origin, origin + side * r * 0.75 + lift * 0.004, b];
                silk.side = dir.cross(Vec3::Y);
                silk.width = 0.00088 + unit(id, k + 600) * 0.0011;
                silk.seed = mix(id ^ mix(930 + k));
                silk.twist = unit(id, k + 777) - 0.5;
                g.axes.push(silk);
            }
        }
    }
}
