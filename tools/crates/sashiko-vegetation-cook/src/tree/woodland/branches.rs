use super::*;
use std::f32::consts::TAU;

const PHYLLOTAXIS: f32 = 2.399_963_1;

fn compass(angle: f32) -> Vec3 {
    Vec3::new(angle.cos(), 0., angle.sin())
}

impl Scaffold {
    /// Record the internodes once. References to earlier internodes also
    /// let the editor inspect and colour the actual branching graph.
    fn limb(
        &mut self,
        parent: Option<usize>,
        radius: f32,
        order: u8,
        count: usize,
        root: bool,
        path: impl Fn(f32) -> (Vec3, f32),
    ) -> usize {
        let start = self.bones.len();
        let base = parent.map_or(Vec3::ZERO, |p| self.bones[p].tip);
        self.limbs.push(Limb {
            start,
            count,
            base,
            radius,
            order,
            root,
        });
        let mut prev = parent;
        for i in 1..=count {
            let t = i as f32 / count as f32;
            let (tip, taper) = path(t);
            self.bones.push(Segment {
                parent: prev,
                tip,
                radius: radius * taper,
                order,
                year: i as u16,
                bud: if root {
                    Bud::Dormant
                } else if i == count {
                    Bud::Growing
                } else {
                    Bud::Spent
                },
                exposure: if root {
                    0.
                } else {
                    ((order as f32 + t) / 3.).min(1.)
                },
                id: self.bones.len() as u64 + 1,
            });
            prev = Some(self.bones.len() - 1);
        }
        start
    }
}

pub(super) fn grow(d: &Design) -> Scaffold {
    let mut tree = Scaffold::default();
    let h = d.height_m;
    let r = d.diameter_cm * 0.005;
    let theta = unit(d.seed, 0) * TAU;
    let heading = compass(theta);
    let cross = heading.cross(Vec3::Y);
    let pine = d.species == Species::Sugi;
    let bush = d.species == Species::Yamatsutsuji;
    let n = if pine {
        49
    } else if bush {
        16
    } else {
        28
    };
    let leader = if pine { 0.993 } else { 0.88 };
    let sway = match d.species {
        Species::Sugi => 0.0018,
        Species::Konara => 0.033,
        Species::Arakashi => 0.025,
        Species::Yamatsutsuji => 0.021,
    };
    let foot = r * if pine { 1.36 } else { 1.58 };
    tree.limb(None, foot, 0, n, false, |t| {
        // Tight basal internodes on a coppicing shrub. Laterals can
        // arise a few centimetres apart instead of a single whorl.
        let t = if bush { t * t } else { t };
        let flexible = if bush { 1. } else { (t * 2.85).min(1.).powi(2) };
        let p = heading * ((d.lean * t.powf(1.32) + sway * (t * 11. + theta).sin() * t) * flexible)
            + cross * (sway * ((t * 9. + theta).cos() - theta.cos()) * (t * 4.).min(1.) * flexible)
            + Vec3::new(
                d.gap_bias * if pine { 0.018 } else { 0.058 } * t * t * flexible,
                t * leader,
                0.,
            );
        let flare = (1. - (t * 11.).min(1.)).powi(3);
        let k = (1. - 0.995 * t).powf(if pine { 0.73 } else { 0.82 }) * 1.08;
        (p * h, (r / foot) * k + flare * (1. - r / foot))
    });
    // Radials leave the collar in unequal sectors. Branching smaller
    // surface roots after the crown keeps its internode identities stable.
    let (salt, spread, burial) = match d.species {
        Species::Konara => (41, 1.03, 0.09),
        Species::Arakashi => (67, 0.93, 0.18),
        Species::Sugi => (73, 1.08, 0.14),
        Species::Yamatsutsuji => (137, 0.82, 0.22),
    };
    let origin = mix(d.seed ^ salt);
    let mut radials = [0; 9];
    let roots = if bush { 4 } else { radials.len() };
    for (i, start) in radials[..roots].iter_mut().enumerate() {
        let u = |j| unit(mix(origin ^ i as u64), j);
        let angle = TAU * (i as f32 + (u(7) - 0.5) * 0.94) / roots as f32;
        let dir = compass(theta + angle);
        // The strongest buttresses run on below one side of the
        // leader. Minor roots sink or divide before their neighbours.
        let major = 0.5 + 0.5 * (angle - 0.52).cos();
        let size = 0.40 + u(1) * 0.48 + major * 0.13;
        let length = r * spread * (3.55 + u(0) * 2.73 + size * 0.98);
        let knee = 0.06 + u(4) * 0.82 + 0.21 * major - burial;
        let bend = (u(3) - 0.5) * 1.23;
        let drop = 0.77 + 0.86 * u(12);
        let phase = u(10) * TAU;
        *start = tree.limb(None, r * size, 1, 6, true, |t| {
            let sweep =
                bend * ((t * 8.73 + phase).sin() - phase.sin()) + 1.55 * t * t * (u(5) - 0.5);
            // A brief rise over the soil, then the root sinks. Side
            // branches start on this same centreline.
            let level = t * (knee - drop * t - 0.82 * t * t + 0.235 * (t * 14. + phase).sin());
            let p = dir * (length * t) + dir.cross(Vec3::Y) * (r * sweep) + Vec3::Y * (r * level);
            (
                p,
                (1. - t * 0.946).powf(1.28 + 0.41 * u(13)) * (1. + 0.083 * (t * 18. + phase).sin()),
            )
        });
    }
    if pine {
        cedar(&mut tree, d, theta, n);
    } else {
        hardwood(&mut tree, d, theta, n);
    }
    if bush {
        return tree;
    }
    for (i, start) in radials.into_iter().enumerate() {
        let id = mix(origin ^ mix(3400 + i as u64));
        let u = |j| unit(id, j);
        if u(1) < 0.17 {
            continue;
        }
        let parent = start + if u(2) < 0.72 { 1 } else { 2 };
        let base = tree.bones[parent].tip;
        let axis = Vec3::new(base.x(), 0., base.z()).normalize_or_zero();
        let side = axis.cross(Vec3::Y) * if u(3) < 0.5 { 1. } else { -1. };
        let radius = tree.bones[parent].radius * (0.64 + 0.24 * u(4));
        tree.limb(Some(parent), radius, 2, 4, true, |t| {
            let advance = axis * ((1.65 + 0.95 * u(6)) * t)
                + side * ((1.03 + 0.97 * u(5)) * t + 0.19 * (t * 6.).sin());
            let y = base.y() * (1. - t) + r * t * (0.29 * u(7) - 0.84 * t + 0.11 * (t * 6.).sin());
            (
                base + advance * r + Vec3::Y * (y - base.y()),
                (1. - t * 0.94).powf(1.3),
            )
        });
    }
    tree
}

fn hardwood(tree: &mut Scaffold, d: &Design, theta: f32, n: usize) {
    let small = d.species == Species::Yamatsutsuji;
    let evergreen = d.species == Species::Arakashi;
    let count = if small {
        14
    } else if evergreen {
        24
    } else {
        21
    };
    let radius = d.crown_m * 0.5;
    let h = d.height_m;
    let height = h * (1. - d.clear);
    let shoot = d.shoot_span();
    for i in 0..count {
        let seed = mix(d.seed ^ ((i + 127) as u64));
        let u = |j| unit(seed, j);
        let t = (i as f32 + u(1) * 0.35) / count as f32;
        // Flushes do not occupy a regular ladder. Long free internodes
        // alternate with groups of rough forks where the leader divided.
        let station = if small {
            t
        } else {
            (t + 0.044 * (t * 17.7 + theta * 0.38).sin() + 0.061 * (u(38) - 0.49)).clamp(0., 1.)
        };
        let origin = if small && i < 9 {
            0.005 + 0.14 * u(8)
        } else {
            d.clear + (0.86 - d.clear) * station
        };
        let segment = if small {
            (origin / 0.88).sqrt()
        } else {
            origin / 0.88
        };
        let parent = ((n as f32 * segment).round() as usize).clamp(1, n) - 1;
        let a = tree.bones[parent].tip;
        let theta =
            theta + i as f32 * PHYLLOTAXIS + (if small { 0.74 } else { 1.15 }) * (u(2) - 0.5);
        let dir = compass(theta);
        let lateral = dir.cross(Vec3::Y);
        // The scaffold of an upland oak divides into several unequal
        // leaders. The open lower laterals are flatter and older.
        let leader = i % 6 == 2;
        let end_height = if leader {
            0.76 + 0.19 * u(3)
        } else {
            (0.25 + t * 0.71 + 0.19 * (u(3) - 0.5)).min(0.968)
        };
        let end_height = if small {
            0.23 + 0.69 * end_height
        } else if leader {
            end_height
        } else if evergreen {
            (0.68 * end_height + 0.31 * t + 0.039 * (u(12) - 0.59)).max(0.095)
        } else {
            (end_height + 0.112 * (u(33) - 0.44)).clamp(0.145, 0.964)
        };
        let y = h * d.clear + height * end_height;
        let lobe = (1. - ((end_height - 0.41) * 1.72).powi(2)).max(0.05).sqrt();
        let light_gap = 1. + 0.13 * (theta * 3. + h).cos();
        let growth = 1. + d.gap_bias * (0.42 * dir.x() - 0.13) * (1. - 0.44 * t);
        let reach = radius
            * lobe
            * growth
            * light_gap
            * (0.66 + u(4) * 0.32)
            * if small { 0.69 + 0.24 * t } else { 1. };
        let v = dir * reach + Vec3::Y * (y - a.y());
        let k = if leader { 0.72 } else { 0.32 + 0.32 * u(5) };
        let diameter = tree.bones[parent].radius * k;
        let len = if small { 7 } else { 8 };
        let bend = 0.06 + 0.18 * u(6);
        let arc = if leader { -0.13 } else { 0.17 * (u(7) - 0.35) };
        let b = tree.limb(Some(parent), diameter, 1, len, false, |q| {
            let turn = q * (1. - q);
            if small {
                // Low, crooked branches turn upwards as the young
                // tips reach the light, above each older woody fork.
                let side = (q * 8. + theta).sin() * 0.21 + (u(9) - 0.5) * 1.1;
                let lift = 0.47 * (0.60 - t) + 0.31 * (q * 6. + theta).cos();
                let p = a
                    + v * q
                    + (dir * (0.49 + 0.63 * u(10)) + lateral * side - Vec3::Y * lift)
                        * reach
                        * turn;
                return (p, (1. - 0.79 * q).powf(0.87));
            }
            // Lignified forks climb away from the bole before the weight
            // of the crown draws them level. Vary the plane of each
            // elbow; keep the terminal outward growth toward a light gap.
            let rise = if leader { -0.27 } else { 0.21 };
            let twist = if u(26) < 0.5 { -1. } else { 1. };
            let pitch = if evergreen { 0.11 } else { 0.23 };
            let wave = theta + u(28) * 5.;
            let horizontal = (q * 11.6 + wave).sin() * 0.14 + (q * 15.7 + theta).cos() * 0.092;
            let vertical = (q * 8.4 + wave).cos() * 0.174 + (q * 16.9 - wave).sin() * 0.111;
            let elbow = pitch * (1. - 2. * q) * (0.42 + u(15));
            let p = a
                + v * q
                + dir * (reach * turn * (rise + horizontal))
                + lateral * (reach * turn * (twist * 4.3 * bend + 0.296 * (q * 8.9 + wave).sin()))
                + Vec3::Y * (reach * turn * (arc * 3.75 + vertical + elbow));
            (p, (1. - 0.93 * q).powf(0.87))
        });
        let branches = if small { 4 } else { 8 };
        for j in 0..branches {
            let seed = mix(seed ^ (j + 1351) as u64);
            let w = |k| unit(seed, k);
            let q = (j as f32 + 0.5) / branches as f32;
            let p = b + ((0.23 + 0.77 * q) * len as f32).floor() as usize;
            let start = tree.bones[p].tip;
            let side = if (j + i) % 2 == 0 { 1. } else { -1. };
            let lateral = compass(theta + side * (0.54 + 1.22 * w(1)));
            let room = if small {
                0.16
            } else if evergreen {
                0.162 + 0.222 * (1. - q)
            } else {
                0.16 + 0.162 * (1. - q)
            };
            let offset = radius * room * (0.48 + 0.66 * w(2));
            let rise = height
                * ((if evergreen { -0.077 } else { -0.045 }) + 0.201 * w(3))
                * (1. - 0.66 * t);
            let goal = start + lateral * offset + Vec3::Y * rise;
            let goal = Vec3::new(goal.x(), goal.y().min(h - shoot * 0.75), goal.z());
            let r = (tree.bones[p].radius * (0.37 + 0.18 * w(5))).max(shoot * 0.019);
            let branch = tree.limb(Some(p), r, 2, 4, false, |s| {
                let bend = if small {
                    Vec3::ZERO
                } else {
                    lateral * ((s * 9. + theta).sin() * 0.47) + Vec3::Y * (w(15) - 0.43)
                };
                let bow = (dir - Vec3::Y * 0.4 + bend) * (offset * s * (1. - s));
                (
                    start + (goal - start) * s + bow,
                    1. - s * if small { 0.56 } else { 0.88 },
                )
            });
            let base = tree.bones[branch + 3].tip;
            let span = if small { 0.66 } else { 1.63 }
                * (0.83 + 0.36 * w(6))
                * (radius / if small { 1.27 } else { 5. }).powf(0.36);
            let outward =
                (lateral * 0.65 + dir * 0.35 + Vec3::Y * (0.24 + t * 0.6)).normalize_or_zero();
            tree.fans.push(Fan {
                anchor: branch + 3,
                base,
                tip: base + outward * (0.245 * span),
                span,
                outward,
                seed,
            });
        }
        let last = tree.bones[b + len - 1].tip;
        let outward = (dir * (1. - t) + Vec3::Y * (0.32 + t)).normalize_or_zero();
        tree.fans.push(Fan {
            anchor: b + len - 1,
            base: last,
            tip: last + outward * (0.57 * shoot),
            span: shoot * 2.15,
            outward,
            seed,
        });
    }
}

fn cedar(tree: &mut Scaffold, d: &Design, theta: f32, n: usize) {
    let start = (n as f32 * d.clear).round().max(1.) as usize;
    let radius = d.crown_m * 0.5;
    for i in start..=n {
        let t = (i - start) as f32 / (n - start) as f32;
        let parent = i - 1;
        let a = tree.bones[parent].tip;
        let spokes = if i == n {
            1
        } else {
            4 + (unit(i as u64, d.seed) * 3.) as usize
        };
        for j in 0..spokes {
            let seed = mix(d.seed ^ (i * 157 + j) as u64);
            let u = |k| unit(seed, k);
            let turn =
                theta + i as f32 * PHYLLOTAXIS + j as f32 * TAU / spokes as f32 + u(0) * 0.54;
            let dir = compass(turn);
            let lobe =
                (0.68 + 0.33 * (t * 4.8).min(1.)) * (0.89 + 0.1 * (turn * 2. + t * 4.5).sin());
            let growth = 1. + d.gap_bias * (0.39 * dir.x() - 0.15) * (1. - 0.62 * t);
            let reach = radius * lobe * growth * (1. - t * 0.986).powf(0.74) * (0.81 + 0.36 * u(1));
            let r = tree.bones[parent].radius * (0.14 + u(5) * 0.13);
            let rise = reach * (0.48 * t - 0.12 + 0.48 * (u(4) - 0.5)) + 0.32 * t;
            let b = tree.limb(Some(parent), r, 1, 5, false, |q| {
                let p = a
                    + dir * (reach * q)
                    + Vec3::Y * (q * rise - reach * 0.69 * q * (1. - q))
                    + dir.cross(Vec3::Y) * (reach * q * (1. - q) * (u(7) - 0.5) * 0.86);
                (p, 1. - 0.9 * q)
            });
            let tip = tree.bones[b + 4].tip;
            let outward = (dir * (1. - t) + Vec3::Y * (0.09 + 0.42 * t)).normalize_or_zero();
            let span = (reach * 0.54 + 0.38) * (0.83 + 0.38 * u(3));
            // Follow the bowed parent. Fill both shoulders with descending
            // sprays further back than the upturned terminal growth.
            tree.fans.push(Fan {
                anchor: b + 4,
                base: tip,
                tip: tip + outward * 0.22,
                span: span * 0.93,
                outward,
                seed,
            });
            let count = if t < 0.69 {
                2
            } else if t < 0.95 {
                1
            } else {
                0
            };
            for k in 0..count {
                let anchor = b + 2 * k + usize::from(u(8) > 0.64);
                let sign = if (j + k + i).is_multiple_of(2) {
                    1.
                } else {
                    -1.
                };
                let side = dir.cross(Vec3::Y) * (sign * (0.47 + u(9) * 0.37));
                let outer = dir + side + Vec3::Y * (0.37 * t - 0.51);
                let from = tree.bones[anchor].tip;
                tree.fans.push(Fan {
                    anchor,
                    base: from,
                    tip: from + outer * (0.205 * reach + 0.16),
                    span: span * 0.81,
                    outward: outer.normalize_or_zero(),
                    seed: mix(seed ^ (117 + k as u64)),
                });
            }
        }
    }
}
