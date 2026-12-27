//! A plant is authored at full resolution: forks carry shoots, lateral axes
//! carry ranked leaves. Mesh reduction never samples new growth or moves a
//! survivor to another node.
use super::*;
use crate::geometry::radial;
use std::f32::consts::TAU;
const GOLDEN: f32 = 2.399_963_1;

pub(super) struct Flush {
    pub fan: Fan,
    pub shoots: Vec<Shoot>,
}
pub(super) struct Shoot {
    /// Fraction of the parent axis retained at all resolutions.
    pub node: f32,
    pub base: Vec3,
    pub tip: Vec3,
    pub side: Vec3,
    pub outward: Vec3,
    pub tone: usize,
    pub form: usize,
    pub pose: Placement,
}
pub(super) struct Form {
    pub twigs: Vec<Twig>,
}
pub(super) struct Twig {
    pub base: Vec3,
    pub tip: Vec3,
    pub leaves: Vec<Blade>,
}
#[derive(Clone, Copy)]
pub(super) struct Blade {
    pub base: Vec3,
    pub span: Vec3,
    pub right: Vec3,
    pub roll: f32,
    pub arch: f32,
    pub cell: usize,
}
fn facing(v: Vec3, fallback: Vec3) -> Vec3 {
    let n = v.normalize_or_zero();
    if n.dot(n) > 0.99 { n } else { fallback }
}

// Approximate the solid angle of competing foliage above a bud. The
// result controls the ratio of sun and shade leaves at growth time.
// All three reductions use the same buds, even on a pruned branch.
fn opening(fan: Fan, neighbours: &[Fan]) -> f32 {
    let mut density = 0.;
    for other in neighbours {
        let delta = other.tip - fan.tip;
        if delta.y() <= 0. {
            continue;
        }
        let d = delta.dot(delta);
        let r = other.span * 0.38;
        if d > 81. * r * r {
            continue;
        }
        density += (delta.y() + r * 0.4) * (r * r) / (d + r * r).powf(1.5);
    }
    (-density * 0.30).exp()
}

pub(super) fn grow(d: &Design, fan: Fan, neighbours: &[Fan]) -> Flush {
    let cedar = d.species == Species::Sugi;
    let bush = d.species == Species::Yamatsutsuji;
    let sky = opening(fan, neighbours);
    let count = ((if cedar {
        12.5
    } else if bush {
        19.
    } else {
        19.9
    }) * d.density
        + unit(fan.seed, 12))
    .floor()
    .max(1.) as usize;
    let axis = fan.tip - fan.base;
    let along = facing(axis, fan.outward);
    let left = facing(along.cross(Vec3::Y), radial(along, 1.));
    let out = facing(left.cross(along), Vec3::Y);
    let pitch = unit(fan.seed, 413) * TAU;
    let mut shoots = Vec::with_capacity(count);
    for k in 0..count {
        let key = mix(fan.seed ^ (k as u64 + 1337));
        let r = |stream| unit(key, stream);
        let az = pitch + GOLDEN * k as f32;
        let a = (k as f32 + r(1) * 0.66) / count as f32;
        let size = fan.span * (0.82 + r(2) * 0.29);
        let radial = left * az.cos() + out * (az.sin() * if cedar { 0.57 } else { 0.76 });
        let up = if cedar {
            -0.24 + 0.26 * a + 0.10 * (r(4) - 0.48)
        } else {
            0.01 + 0.17 * r(4)
        };
        let mut delta = radial * 0.42 + along * (0.17 + 0.24 * r(3)) + Vec3::Y * up;
        if k == 0 {
            delta = along * 0.32 + Vec3::Y * up;
        }
        let tip = fan.base + axis * (if k == 0 { 1. } else { a }) + delta * size;
        let span = d.shoot_span();
        // The leading shoot continues exactly from the last node.
        let node = if k == 0 { 1. } else { (a - 0.16).max(0.) };
        let anchor = fan.base + axis * node;
        let v = tip - anchor;
        let base = tip - v * (span * (0.92 + 0.37 * r(7)) / v.length().max(1e-5)).min(1.);
        let sprout = facing(tip - base, along);
        let side0 = facing(sprout.cross(Vec3::Y), left);
        let roll = (r(5) - 0.5) * if cedar { 1.86 } else { 2.45 };
        let side = side0 * roll.cos() + sprout.cross(side0) * roll.sin();
        let outward = facing(
            fan.outward * 0.35 + Vec3::Y * (0.22 + sky * 0.25) + radial * 0.57 + sprout * 0.32,
            Vec3::Y,
        );
        let light =
            (tip.y() / d.height_m * 0.44 + 0.6 * sky + 0.49 * radial.y() - 0.15).clamp(0.07, 0.93);
        let tone = usize::from(r(13) < light) * 4 + ((r(12) * 4.) as usize).min(3);
        // Eight pigmentation cells times six independent branching habits.
        // The branch frame includes the length of the actual annual shoot.
        let form = tone * 6 + ((r(39) * 6.) as usize).min(5);
        let growth = 0.89 + 0.24 * r(73);
        let pose = Placement {
            base,
            axes: [
                side * growth,
                (tip - base) / span,
                side.cross(sprout) * growth,
            ],
        };
        shoots.push(Shoot {
            node,
            base,
            tip,
            side,
            outward,
            tone,
            form,
            pose,
        });
    }
    Flush { fan, shoots }
}

pub(super) const FORMS: usize = 48;

/// A local annual shoot. The main vein grows along +Y, lateral axes
/// carry a separate phyllotaxis from the growth of the whole crown.
pub(super) fn form(d: &Design, id: usize) -> Form {
    let cedar = d.species == Species::Sugi;
    let bush = d.species == Species::Yamatsutsuji;
    let tone = id / 6;
    let light = if tone >= 4 { 0.89 } else { 0.16 };
    let key = mix(d.seed ^ ((id as u64 + 7) * 67293));
    let span = d.shoot_span();
    let base = Vec3::ZERO;
    let tip = Vec3::Y * span;
    let side = Vec3::X;
    let sprout = Vec3::Y;
    let n = if cedar {
        13
    } else if bush {
        4
    } else {
        5
    };
    let mut twigs = Vec::with_capacity(n);
    for j in 0..n {
        let seed = mix(key ^ (4765 + j as u64));
        let w = |k| unit(seed, k);
        let t = if j == 0 {
            if cedar { 0.58 } else { 0.68 }
        } else {
            0.07 + (0.79 * (j as f32 - 0.5) / (n - 1) as f32) + 0.05 * w(30)
        };
        let b = base + (tip - base) * t;
        let az = if cedar {
            GOLDEN * j as f32 + (w(3) - 0.5) * 0.35
        } else {
            (j % 2) as f32 * std::f32::consts::PI + (w(3) - 0.5) * 1.84
        };
        let cross = side * az.cos() + sprout.cross(side) * az.sin();
        let reach = span * (0.29 + 0.175 * w(11)) * (1. - 0.44 * t) * if cedar { 1.09 } else { 1. };
        let direction = if cedar {
            cross * (1.35 - 0.71 * t) + sprout * (0.51 + 0.42 * w(13) + 0.39 * t)
        } else {
            cross + sprout * (0.24 + w(14) * 0.51)
        };
        let end = if j == 0 {
            tip
        } else {
            b + facing(direction, cross) * reach
        };
        let count = if cedar {
            (reach * 480.).round().clamp(60., 147.) as usize
        } else if bush {
            5 + usize::from(w(7) > 0.45)
        } else {
            6 + usize::from(w(7) > 0.43)
        };
        let axis = facing(end - b, sprout);
        let left = facing(axis.cross(Vec3::Z), side);
        let mut leaves = Vec::with_capacity(count);
        for i in 0..count {
            let bud = mix(seed ^ (1081 + i as u64));
            let m = |j| unit(bud, j);
            let t = if i == 0 {
                1.
            } else {
                0.04 + 0.946 * (i as f32 - 0.48 + 0.24 * m(19)) / (count - 1) as f32
            };
            let base = b + (end - b) * t;
            let phase = if cedar {
                GOLDEN * i as f32 + w(21) * TAU
            } else {
                (i % 2) as f32 * std::f32::consts::PI
                    + (m(6) - 0.5) * 1.58
                    + 2.6 * (t - 0.5) * (w(9) - 0.5)
            };
            let ray = left * phase.cos() + axis.cross(left) * phase.sin();
            let dir = if cedar {
                facing(ray * (1.15 - 0.46 * t) + axis * (0.58 + 0.67 * t), axis)
            } else if i == 0 {
                axis
            } else {
                facing(
                    ray + axis * (0.28 + t * 0.68) + Vec3::Y * (m(1) - 0.61) * 0.45,
                    axis,
                )
            };
            let side = if cedar {
                facing(dir.cross(axis), left)
            } else {
                facing(dir.cross(Vec3::Z), left)
            };
            let roll = (m(14) - 0.5) * if cedar { 0.91 } else { 1.56 };
            let right = side * roll.cos() + dir.cross(side) * roll.sin();
            let len = if cedar {
                (0.023 + 0.009 * m(31)) * (1. - 0.33 * t * t)
            } else {
                span * (0.184 + 0.063 * m(31)) * (1.14 - 0.2 * t) * if bush { 0.88 } else { 1. }
            };
            let sun = usize::from(m(42) < (light * 0.55 + 0.28 * t + 0.17 * (tone / 4) as f32)) * 4;
            let cell = sun + (m(22) * 4.) as usize % if cedar { 2 } else { 4 };
            let width = if cedar {
                0.003 + 0.0015 * m(9)
            } else {
                len * (0.98 + 0.22 * m(10))
            };
            leaves.push(Blade {
                base,
                span: dir * len,
                right: right * width,
                cell,
                roll: (m(21) - 0.5) * 0.62,
                arch: if cedar {
                    -0.06 - 0.052 * m(7)
                } else {
                    0.037 + 0.128 * m(7)
                },
            });
        }
        twigs.push(Twig {
            base: b,
            tip: end,
            leaves,
        });
    }
    Form { twigs }
}
