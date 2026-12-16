use super::{Error, HerbDesign, HerbKind, Tile, Vec3};
use crate::{mix, unit};

/// A quadratic midrib and the direction across its base. The outline and
/// texture are independent of tessellation, including the reduced level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Organ {
    pub curve: [Vec3; 3],
    pub across: Vec3,
    pub width: f32,
    pub twist: f32,
    pub tile: Tile,
    pub shape: Shape,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Shape {
    Blade,
    Frond,
    Bamboo,
    Stem,
    FlowerLeaf,
    Petal,
    Disc,
    Bud,
    Grain,
}

impl Organ {
    pub fn point(&self, t: f32) -> Vec3 {
        let [a, b, c] = self.curve;
        a * ((1. - t) * (1. - t)) + b * (2. * t * (1. - t)) + c * (t * t)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HerbSkeleton {
    pub(super) design: HerbDesign,
    pub(super) organs: Vec<Organ>,
}

impl HerbSkeleton {
    pub fn design(&self) -> &HerbDesign {
        &self.design
    }
    pub fn axes(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        let count = if self.design.patch {
            self.design.herb.clumps()
        } else {
            1
        };
        (0..count).flat_map(move |i| {
            self.organs
                .iter()
                .map(move |o| super::patch::axis(&self.design, i, o.curve))
        })
    }
}

const GOLDEN: f32 = 2.399_963_1;
fn direction(a: f32) -> Vec3 {
    Vec3::new(a.cos(), 0., a.sin())
}

pub fn grow_herb(d: &HerbDesign) -> Result<HerbSkeleton, Error> {
    d.validate()?;
    let mut organs = Vec::new();
    let phase = unit(d.seed, 0) * std::f32::consts::TAU;
    let height = d.height * (0.42 + 0.58 * d.maturity);
    for i in 0..d.shoots {
        let key = mix(u64::from(i)) ^ d.seed;
        let rnd = |n| unit(key, n);
        let age = (i as f32 + 0.5) / d.shoots as f32;
        let azimuth = phase + GOLDEN * i as f32 + (rnd(1) - 0.5) * 0.72;
        let out = direction(azimuth);
        let across = out.cross(Vec3::Y);
        let twist = (rnd(2) - 0.5) * d.twist * 2.6;
        let h = height
            * (0.76 + 0.39 * rnd(3))
            * if d.herb == HerbKind::Grass {
                1.06 - 0.27 * age
            } else {
                1.
            };
        let width = d.width * (0.74 + 0.41 * rnd(4));
        let spread = d.spread * (0.21 + age * 0.79) * (0.73 + rnd(5) * 0.44);
        let old = rnd(6) < age * d.senescence * 1.75;
        let root = out * (spread * 0.11);
        match d.herb {
            HerbKind::Grass | HerbKind::Fern => {
                let grass = d.herb == HerbKind::Grass;
                let root = root * if grass { 0.74 } else { 0.48 };
                let bend = d.arch * (age * (0.74 + 0.44 * rnd(11))).min(1.);
                let tip = root + out * spread + Vec3::Y * (h * (1. - bend * 0.98));
                // Short, upright blades need less curvature than old leaves.
                // Keep a smooth silhouette with only two or three segments.
                let arch = if grass {
                    0.63 + (0.04 + 0.32 * rnd(15)) * bend
                } else {
                    0.65 + 0.48 * bend
                };
                let control = root
                    + out * (spread * (0.09 + 0.36 * rnd(7)))
                    + Vec3::Y * (h * arch)
                    + across * (spread * (rnd(14) - 0.5) * 0.54);
                let (tile, shape) = if grass {
                    (if old { Tile::Straw } else { Tile::Blade }, Shape::Blade)
                } else {
                    (
                        if old || rnd(8) < 0.28 {
                            Tile::PaleFrond
                        } else {
                            Tile::Frond
                        },
                        Shape::Frond,
                    )
                };
                organs.push(Organ {
                    curve: [root, control, tip],
                    width,
                    across,
                    twist,
                    tile,
                    shape,
                });
                if grass && i < 2 && (i == 0 && d.maturity > 0.6 || rnd(9) < d.maturity * 0.71) {
                    let head = root + Vec3::Y * h * 1.21 + out * (spread + h * 0.055);
                    panicle(&mut organs, root, head, across, width);
                }
            }
            HerbKind::Sasa => {
                let end = out * spread + Vec3::Y * h;
                // All nodes lie on the same straight internode at both LODs.
                // Bending the culm without inserting matching nodes opens
                // gaps between its reduced mesh and the attached leaves.
                let culm = stem(root, end, across, 0.006, Tile::Culm);
                organs.push(culm);
                let axis = direction(azimuth + 0.63);
                for k in 0..5 {
                    let t = 0.52 + 0.12 * k as f32;
                    let a = culm.point(t);
                    let side = if k % 2 == 0 { 1. } else { -1. };
                    let dir =
                        (axis * side + out * 0.5 + direction(azimuth + t) * rnd(13 + k) * 0.56)
                            .normalize_or_zero();
                    let length = h * (0.31 + 0.18 * rnd(19 + k));
                    let slope = t - 0.5 - d.arch * (0.78 + 0.68 * rnd(24 + k));
                    let c = a + (dir + Vec3::Y * slope) * length;
                    let arch = 0.18 + d.arch * 0.32 + 0.13 * rnd(29 + k);
                    let b = (a + c) * 0.5 + Vec3::Y * (arch * length);
                    organs.push(Organ {
                        curve: [a, b, c],
                        width,
                        across: dir.cross(Vec3::Y),
                        twist,
                        tile: if k == 4 || old {
                            Tile::Young
                        } else {
                            Tile::Bamboo
                        },
                        shape: Shape::Bamboo,
                    });
                }
            }
            HerbKind::BlueFlower | HerbKind::YellowFlower => {
                let blue = d.herb == HerbKind::BlueFlower;
                let top = out * spread + Vec3::Y * h;
                let mut stalk = stem(
                    root,
                    top,
                    across,
                    if blue { 0.0024 } else { 0.0031 },
                    Tile::Stem,
                );
                if !blue {
                    stalk.curve[1] = root + Vec3::Y * h * 0.54 + across * spread * twist * 0.27;
                }
                organs.push(stalk);
                for k in 0..4 {
                    let leaf = direction(azimuth + GOLDEN * k as f32);
                    let a = if blue {
                        stalk.point(0.15 + 0.14 * k as f32)
                    } else {
                        root
                    };
                    let len = h * (0.62 + rnd(15 + k) * 0.32) * if blue { 0.39 } else { 1. };
                    let b = a + (leaf * 0.39 + Vec3::Y * 0.67) * len;
                    let c = a + (leaf + Vec3::Y * (0.22 + rnd(20 + k) * 0.68 - d.arch * 0.5)) * len;
                    organs.push(Organ {
                        curve: [a, b, c],
                        width,
                        across: leaf.cross(Vec3::Y),
                        twist,
                        tile: if old && k < 2 {
                            Tile::DryLeaf
                        } else {
                            Tile::Leaf
                        },
                        shape: Shape::FlowerLeaf,
                    });
                }
                let size = if blue { 0.0185 } else { 0.038 };
                let tilt = if blue { 0.81 } else { 0.46 };
                let normal = (Vec3::Y + out * (tilt * rnd(8)) + across * (rnd(10) - 0.5))
                    .normalize_or_zero();
                let open = (d.bloom * 1.38 - rnd(9) * 0.55).clamp(0., 1.);
                blossom(
                    &mut organs,
                    d,
                    top,
                    normal,
                    size * (0.75 + 0.36 * rnd(11)),
                    open,
                    azimuth,
                );
                if blue {
                    let a = stalk.point(0.64);
                    let b = top + across * h * 0.19 - Vec3::Y * h * 0.11;
                    organs.push(stem(a, b, out, 0.002, Tile::Stem));
                    blossom(
                        &mut organs,
                        d,
                        b,
                        (Vec3::Y + across * 0.95).normalize_or_zero(),
                        size * 0.86,
                        open * rnd(12),
                        azimuth + 1.,
                    );
                }
            }
        }
    }
    Ok(HerbSkeleton {
        design: d.clone(),
        organs,
    })
}

fn stem(a: Vec3, b: Vec3, across: Vec3, width: f32, tile: Tile) -> Organ {
    Organ {
        curve: [a, (a + b) * 0.5, b],
        across,
        width,
        twist: 0.,
        tile,
        shape: Shape::Stem,
    }
}

// A flowering culm grows from the base of the tuft. Each spikelet
// starts on its straight axis and gets shorter towards the tip.
fn panicle(organs: &mut Vec<Organ>, root: Vec3, head: Vec3, across: Vec3, width: f32) {
    let culm = stem(root, head, across, width * 0.18, Tile::Culm);
    organs.push(culm);
    let axis = head - root;
    for k in 0..4 {
        let t = k as f32 / 3.;
        let p = culm.point(0.81 + 0.15 * t);
        let side = if k % 2 == 0 { 1. } else { -1. };
        let q =
            p + axis * (0.07 - 0.018 * t) + across * (axis.length() * side * (0.046 - 0.03 * t));
        organs.push(Organ {
            curve: [p, (p + q) * 0.5, q],
            width: width * (0.68 - 0.16 * t),
            across,
            twist: 0.,
            tile: Tile::Plume,
            shape: Shape::Grain,
        });
    }
}

fn blossom(
    organs: &mut Vec<Organ>,
    d: &HerbDesign,
    base: Vec3,
    n: Vec3,
    r: f32,
    open: f32,
    az: f32,
) {
    let u = n.cross(Vec3::X).normalize_or_zero();
    let v = n.cross(u);
    let blue = d.herb == HerbKind::BlueFlower;
    if open < 0.26 {
        organs.push(Organ {
            curve: [base, base + n * r * 0.4, base + n * r * 0.82],
            across: u,
            width: r * 0.68,
            twist: 0.,
            tile: Tile::Bud,
            shape: Shape::Bud,
        });
        return;
    }
    let flower = base + n * r * 0.042;
    for j in 0..d.petals {
        let sector = j as f32 * std::f32::consts::TAU / d.petals as f32;
        let angle = az + sector + (sector * 3. + az).sin() * 0.15 / d.petals as f32;
        let radial = u * angle.cos() + v * angle.sin();
        let lift = 1.02 - open + 0.12 * (angle * 3.).cos();
        let a = base + radial * r * 0.016;
        let b = base + (radial * (0.47 * open) + n * (0.046 + lift * 0.3)) * r;
        let c = base + (radial * (open * 0.84 + 0.16) + n * lift) * r;
        organs.push(Organ {
            curve: [a, b, c],
            across: radial.cross(n),
            width: r * if blue { 3.48 } else { 5.52 } / d.petals as f32,
            twist: d.twist * 0.46 * angle.sin(),
            tile: if blue { Tile::Blue } else { Tile::Ray },
            shape: Shape::Petal,
        });
    }
    let radius = r * if blue { 0.265 } else { 0.355 };
    organs.push(Organ {
        curve: [flower - v * radius, flower, flower + v * radius],
        across: u,
        width: 2. * radius,
        twist: 0.,
        tile: if blue { Tile::Pollen } else { Tile::Gold },
        shape: Shape::Disc,
    });
}
