//! Shared botanical primitives and the CPU reference used by the editor and shadows.
use crate::{Mesh, Vec3, Vertex};
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Culm,
    Leaf,
    Stem,
    Silk,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    pub curve: [Vec3; 3],
    pub side: Vec3,
    pub width: f32,
    pub fold: f32,
    pub twist: f32,
    pub part: Part,
    pub tile: u8,
    pub seed: u64,
    pub root: Vec3,
    pub stiffness: f32,
    pub ambient: f32,
    pub plant: u64,
    pub origin: Vec3,
    pub damage: f32,
}
impl Axis {
    pub fn point(&self, t: f32) -> Vec3 {
        let [a, b, c] = self.curve;
        a * ((1. - t) * (1. - t)) + b * (2. * t * (1. - t)) + c * (t * t)
    }
}
/// Independent streams indexed by bud identity. Culling one limb never shifts
/// the random sequence of a sibling.
pub fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

pub fn unit(seed: u64, stream: u64) -> f32 {
    (mix(seed ^ stream.wrapping_mul(0x9e3779b97f4a7c15)) >> 40) as f32 / 16777216.
}
pub fn tangent_frame(n: Vec3, du: Vec3, sign: f32) -> [f32; 4] {
    let t = du - n * n.dot(du);
    let t = if t.dot(t) < 1e-8 {
        radial(n, 0.)
    } else {
        t.normalize_or_zero()
    };
    [t.x(), t.y(), t.z(), sign]
}

/// Transport a radial basis about an axis, including vertical trunks.
pub fn radial(axis: Vec3, angle: f32) -> Vec3 {
    let reference = if axis.x().abs() < 0.95 {
        Vec3::X
    } else {
        Vec3::Z
    };
    let v = axis.cross(reference).normalize_or_zero();
    let u = v.cross(axis);
    u * angle.cos() + v * angle.sin()
}

impl Axis {
    pub fn emit(&self, m: &mut Mesh, (n, w): (usize, usize)) {
        let a = self;
        let [p, q, r] = a.curve;
        let stem = matches!(a.part, Part::Stem | Part::Culm);
        let leaf = a.part == Part::Leaf;
        for i in 0..=n {
            let linear = i as f32 / n as f32;
            // Put more rings near the tightest part of a bowed blade.
            let t = if leaf && n >= 4 {
                linear + 0.055 * (linear * std::f32::consts::TAU).sin()
            } else {
                linear
            };
            let dir = ((q - p) * (1. - t) + (r - q) * t).normalize_or_zero();
            let face = dir.cross(a.side).normalize_or_zero();
            let (sn, cs) = (t * a.twist).sin_cos();
            let across = face.cross(dir) * cs + face * sn;
            let up = dir.cross(across);
            let center = a.point(t);
            let taper = if stem {
                1. - 0.2 * t
            } else if leaf {
                (0.58 + 0.42 * (t * 5.).min(1.)) * (1. - 0.985 * t.powf(2.25))
            } else {
                1. - 0.79 * t
            };
            for j in 0..=w {
                let u = j as f32 / w as f32;
                let x = 2. * u - 1.;
                let (shift, normal, tan) = if stem {
                    let (sn, cs) = (u * std::f32::consts::TAU).sin_cos();
                    let radial = up * cs + across * sn;
                    (radial, radial, across * cs - up * sn)
                } else {
                    let ridge = if a.tile >= 8 && leaf { 0.108 } else { 0. };
                    let steep = 2. * x * a.fold
                        - if x.abs() < 0.27 {
                            ridge * 3.6 * x.signum()
                        } else {
                            0.
                        };
                    let relief = a.fold * x * x + ridge * (1. - x.abs() * 4.).max(0.);
                    let ragged = if x.abs() > 0.9 && t > 0.61 {
                        a.damage * unit(a.seed, i as u64)
                    } else {
                        0.
                    };
                    (
                        across * x * (1. - ragged) + up * relief,
                        (up - across * steep).normalize_or_zero(),
                        across + up * steep,
                    )
                };
                let pos = center + shift * (a.width * 0.5 * taper);
                // The basal sheaths are fixed. The culm and every filament above it
                // share one root-space shear, including at the attachment point.
                let amt = match a.part {
                    Part::Stem => 0.,
                    Part::Leaf => t * (0.7 + 0.3 * t),
                    Part::Culm => t,
                    Part::Silk => 1.,
                };
                let amt = if pos.y() - a.root.y() < 0.001 {
                    0.
                } else {
                    amt
                };
                let idx = m.vertices.len() as u32;
                m.vertices.push(Vertex {
                    position: pos,
                    normal,
                    uv: [
                        (a.tile as f32 + 0.04 + 0.92 * u) / 16.,
                        0.002
                            + 0.996
                                * if leaf {
                                    t * (a.ambient + (1. - a.ambient) * t)
                                } else {
                                    t
                                },
                    ],
                    tangent: tangent_frame(normal, tan, -1.),
                    wind: [amt, t],
                });
                if i > 0 && j > 0 {
                    let b = idx - (w as u32 + 1);
                    m.indices.extend([b - 1, idx - 1, b, b, idx - 1, idx]);
                }
            }
        }
    }
}
