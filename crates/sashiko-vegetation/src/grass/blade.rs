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
    /// Present on blades attached to an upright shoot. Coarser strips ignore it.
    pub collar: Option<Collar>,
}
/// A ring is numbered from the ground. A sector is the centre of the
/// outer arc the leaf wraps around, in sixths of a turn from local +X.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collar {
    pub tip: Vec3,
    pub diameter: f32,
    pub ring: u8,
    pub sector: u8,
}
impl Collar {
    pub fn code(self) -> u8 {
        6 * self.ring + self.sector
    }
}

impl Axis {
    pub fn sheath(&self) -> bool {
        self.part == Part::Stem && self.curve[0].y() < self.curve[2].y()
    }
    pub fn rings(&self) -> usize {
        if self.tile >= 8 { 11 } else { 5 }
    }
    pub fn point(&self, t: f32) -> Vec3 {
        let [a, b, c] = self.curve;
        a * ((1. - t) * (1. - t)) + b * (2. * t * (1. - t)) + c * (t * t)
    }
}
/// Width relative to the authored ribbon. Also used for leaf area at upload.
pub(super) fn leaf_taper(t: f32) -> f32 {
    (0.58 + 0.42 * (t * 5.).min(1.)) * (1. - 0.985 * t.powf(2.25))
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

/// Shared by the tube and the first two rows of its blades. Transport
/// the XZ basis by the shortest rotation from +Y to the bent tangent.
/// Keep this construction in sync with meadow_collar.hlsli.
#[derive(Clone, Copy)]
struct Ring {
    center: Vec3,
    dir: Vec3,
    radius: f32,
}
impl Ring {
    fn new(root: Vec3, tip: Vec3, width: f32, i: usize, count: usize) -> Self {
        let t = (i as f32 - 0.5).max(0.) / count as f32;
        let d = tip - root;
        let bow = (Vec3::Y * d.length() - d.normalize_or_zero() * d.y()) * 0.16;
        Self {
            center: root + (d + bow * (1. - t)) * t,
            dir: (d + bow * (1. - 2. * t)).normalize_or_zero(),
            radius: width * (0.5 - 0.18 * t * t),
        }
    }
    fn radial(self, j: usize, sides: usize) -> Vec3 {
        let angle = (j % sides) as f32 * std::f32::consts::TAU / sides as f32;
        let (s, c) = angle.sin_cos();
        let v = Vec3::new(c, 0., s);
        v - (self.dir + Vec3::Y) * (v.dot(self.dir) / (1. + self.dir.y()))
    }
}
/// Both end rows of a collar use the same meridian of the sheath. The
/// previous section gives its actual polygon slope, even on a tapered shoot.
#[derive(Clone, Copy)]
struct Insertion {
    base: Ring,
    prior: Ring,
    sector: usize,
    v: f32,
}
impl Insertion {
    fn new(a: &Axis, c: Collar, w: usize) -> Self {
        let frame = |index| Ring::new(a.root, c.tip, c.diameter, index, a.rings());
        let ring = usize::from(c.ring);
        Self {
            base: frame(ring),
            prior: frame(ring - 1),
            sector: usize::from(c.sector) * (w / 2),
            v: 0.08 * f32::from(c.ring) / a.rings() as f32,
        }
    }
}

impl Axis {
    pub fn emit(&self, m: &mut Mesh, (n, w): (usize, usize)) {
        let a = self;
        let [p, q, r] = a.curve;
        let stem = matches!(a.part, Part::Stem | Part::Culm);
        let leaf = a.part == Part::Leaf;
        let tube = a.sheath() && w >= 6;
        let collar = a
            .collar
            .filter(|_| leaf && w >= 2 && n >= 3)
            .map(|c| Insertion::new(a, c, w));
        let start = collar.map_or(p, |c| {
            c.base.center + c.base.radial(c.sector, 3 * w) * c.base.radius
        });
        for i in 0..=n {
            let linear = if collar.is_some() {
                i.saturating_sub(1) as f32 / (n - 1) as f32
            } else {
                i as f32 / n as f32
            };
            // Put more rings near the tightest part of a bowed blade.
            let t = if leaf && n >= 4 {
                linear + 0.055 * (linear * std::f32::consts::TAU).sin()
            } else {
                linear
            };
            let dir = ((q - start) * (1. - t) + (r - q) * t).normalize_or_zero();
            let face = dir.cross(a.side).normalize_or_zero();
            let (sn, cs) = (t * a.twist).sin_cos();
            let across = face.cross(dir) * cs + face * sn;
            let up = dir.cross(across);
            let center = a.point(t) + (start - p) * ((1. - t) * (1. - t));
            let section = if tube {
                Some((Ring::new(p, r, a.width, i, n), 0))
            } else {
                collar.filter(|_| i <= 1).map(|c| (c.base, c.sector))
            };
            let taper = if stem {
                1. - 0.2 * t
            } else if leaf {
                leaf_taper(t)
            } else {
                1. - 0.79 * t
            };
            for j in 0..=w {
                let u = j as f32 / w as f32;
                let x = 2. * u - 1.;
                let (shift, mut normal, mut tan) = if stem {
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
                let pos = if let Some((ring, k)) = section {
                    // Reverse the arc on the leaf so its front faces inward.
                    let radial = if tube {
                        ring.radial(j, w)
                    } else {
                        ring.radial(k + w / 2 + 3 * w - j, 3 * w)
                    };
                    normal = if tube { radial } else { -radial };
                    tan = normal.cross(ring.dir);
                    let pos = ring.center + radial * ring.radius;
                    if let Some(c) = collar.filter(|_| i == 1) {
                        let prior = c.prior;
                        let prev = prior.radial(k + w / 2 + 3 * w - j, 3 * w);
                        let edge =
                            ring.center - prior.center + radial * ring.radius - prev * prior.radius;
                        pos + edge * (ring.radius / edge.length().max(1e-10)).min(0.45)
                    } else {
                        pos
                    }
                } else {
                    center + shift * (a.width * 0.5 * taper)
                };
                // Share the shoot joint and its weight across the collar.
                let amt = match a.part {
                    Part::Stem if tube => 0.32,
                    Part::Stem => 0.,
                    Part::Leaf if collar.is_some() => 0.32 + 0.68 * t * (0.7 + 0.3 * t),
                    Part::Leaf => t * (0.7 + 0.3 * t),
                    Part::Culm => t,
                    Part::Silk => 1.,
                };
                let amt = if !tube && collar.is_none() && pos.y() - a.root.y() < 0.001 {
                    0.
                } else {
                    amt
                };
                let tile = if tube { a.tile / 8 * 8 } else { a.tile };
                let idx = m.vertices.len() as u32;
                m.vertices.push(Vertex {
                    position: pos,
                    normal,
                    uv: [
                        (tile as f32 + 0.04 + 0.92 * u) / 16.,
                        0.002
                            + 0.996
                                * if leaf {
                                    let v = t * (a.ambient + (1. - a.ambient) * t);
                                    collar.map_or(v, |c| {
                                        let base = c.v;
                                        if i == 0 {
                                            base
                                        } else {
                                            base + 0.006 + (1. - base - 0.006) * v
                                        }
                                    })
                                } else if tube {
                                    t * 0.08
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
