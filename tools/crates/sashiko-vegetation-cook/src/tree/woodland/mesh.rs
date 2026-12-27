//! The leader carries world-scale bark. Compound fans are anchored to
//! the same growing points as the detailed shoots even after reduction.
use super::*;
mod blade;
mod foot;
mod sweep;
use crate::geometry::{radial, tangent_frame};
use std::f32::consts::TAU;

fn facing(v: Vec3, fallback: Vec3) -> Vec3 {
    let n = v.normalize_or_zero();
    if n.dot(n) > 0.99 { n } else { fallback }
}

struct Spray {
    base: Vec3,
    tip: Vec3,
    side: Vec3,
    up: Vec3,
    width: f32,
    cell: usize,
    seed: u64,
}
impl Spray {
    fn emit(&self, mesh: &mut Mesh, height: f32) {
        // Two half-folds and a single tip. The cedar atlas narrows
        // towards the leader, leaving the two far corners empty.
        let axis = self.tip - self.base;
        let first = mesh.vertices.len() as u32;
        let bow = self.width * (unit(self.seed, 21) - 0.61) * 0.31;
        let cell = [self.cell % CELLS, self.cell / CELLS];
        let forward = facing(axis, Vec3::Y);
        let flip = self.side.cross(forward).dot(self.up) < 0.;
        for (k, t) in [
            (0, 0.),
            (1, 0.),
            (2, 0.),
            (0, 0.588),
            (1, 0.50),
            (2, 0.588),
            (1, 1.),
        ] {
            let u = k as f32 * 0.5;
            let s = u - 0.5;
            let bend = bow * (t * (1. - t) * 4.);
            let pivot = self.base + axis * t + Vec3::Y * bend;
            let pitch = (t - 0.44) * (unit(self.seed, 25) - 0.5) * 1.1;
            let across = facing(self.side + self.side.cross(forward) * pitch, self.side);
            // Pitch the sprays independently. Leaf normals follow both
            // the drooping flanks and their changing position in a shoot.
            let plane = across.cross(forward);
            let flank = if flip { -plane } else { plane };
            let roll =
                (0.23 + 0.44 * unit(self.seed, 31 + k)) * (0.25 + 0.75 * (3.7 * t * (1. - t)));
            let p = pivot + (across * s - flank * (roll * s.abs())) * self.width;
            let normal = facing(
                self.up
                    + flank * (0.29 * roll)
                    + across * ((0.96 + 0.58 * roll) * s)
                    + forward * ((t - 0.4) * 0.54),
                Vec3::Y,
            );
            let tangent = across - flank * (2. * s * roll);
            let sign = if normal.cross(tangent).dot(forward) > 0. {
                -1.
            } else {
                1.
            };
            let uv = [
                (cell[0] as f32 + u) / CELLS as f32,
                (cell[1] as f32 + ATTACH * (1. - t)) / CELLS as f32,
            ];
            let h = (p.y() / height).clamp(0., 1.);
            mesh.vertices.push(Vertex {
                position: p,
                normal,
                uv,
                tangent: tangent_frame(normal, tangent, sign),
                wind: [h * h, 0.18 + 0.82 * t],
            });
        }
        for [a, b, c] in [
            [0, 1, 3],
            [1, 4, 3],
            [1, 2, 4],
            [2, 5, 4],
            [3, 4, 6],
            [4, 5, 6],
        ] {
            let (b, c) = if flip { (c, b) } else { (b, c) };
            mesh.indices.extend([first + a, first + b, first + c]);
        }
    }
}

/// A thin woody connection, down to the actual attachment point in the
/// reduced skeleton. No dependence on a particular opaque pixel of a leaf.
fn twig(wood: &mut Mesh, a: Vec3, b: Vec3, r: f32, h: f32, compact: bool) {
    let v = b - a;
    if v.dot(v) < 1e-9 {
        return;
    }
    let length = v.length();
    let f = v / length;
    let side = radial(f, 0.);
    let down = side.cross(f);
    let i = wood.vertices.len() as u32;
    // Parameterize along the wood, including horizontal stems.
    let origin = 0.17 * a.x() + 0.38 * a.z();
    let offset = 0.72 - a.y() * 0.53;
    let mut point = |p: Vec3, n: Vec3, tangent: Vec3, u: f32, t: f32| {
        wood.vertices.push(Vertex {
            position: p,
            normal: n,
            uv: [origin + u, offset - t * 1.83],
            tangent: tangent_frame(n, tangent, -1.),
            wind: [(p.y() / h).clamp(0., 1.).powi(2), 0.],
        });
    };
    if compact {
        point(a - side * r, down, side, 0., 0.);
        point(a + side * r, down, side, r * 4., 0.);
        point(b, down, side, r * 2., length);
        wood.indices.extend([i, i + 1, i + 2]);
        return;
    }
    // One pointed end, embedded base. No exposed tube mouth where the
    // terminal leader takes over from the thicker axis beneath it.
    let sides = if r >= 0.006 {
        6
    } else if r >= 0.0028 {
        4
    } else {
        3
    };
    let base = a - f * (r * 0.74);
    let extent = r * TAU / 0.62;
    let slope = (r / length).min(1.);
    let mut prev = i;
    for k in 0..=sides {
        let t = k as f32 / sides as f32;
        let ray = radial(f, t * TAU);
        let n = facing(ray + f * slope, ray);
        let across = f.cross(ray);
        point(base + ray * r, n, across, t * extent, 0.);
        if k > 0 {
            let mid = radial(f, (t - 0.5 / sides as f32) * TAU);
            point(
                b,
                facing(mid + f * slope, mid),
                f.cross(mid),
                (t - 0.5 / sides as f32) * extent,
                length,
            );
            let j = i + 2 * k;
            wood.indices.extend([prev, j - 1, j]);
            prev = j - 1;
        }
    }
}

// Enclose the axes of the actual finer needles. The first reduction
// also retains a regular subsequence of the exposed spiral.
fn scaly_tip(mesh: &mut Mesh, twig: &flush::Twig, lod: usize) {
    let f = facing(twig.tip - twig.base, Vec3::Y);
    let first = mesh.vertices.len() as u32;
    let cell = twig.leaves[0].cell;
    let id = (cell & 4) + 2 + lod;
    let up = radial(f, (cell + 2) as f32 * 0.989);
    let side = f.cross(up);
    let width = if lod == 0 { 0.065 } else { 0.071 };
    let mut v = |s: f32, t: f32, r: f32| {
        let axis = twig.tip - twig.base + f * 0.021;
        let p = twig.base + axis * t + (side * (s * 0.5) + up * r) * (width * (1. - 0.24 * t));
        let normal = facing(up + side * s + f * ((t - 0.5) * 0.55), up);
        let uv = [
            ((id % 4) as f32 + 0.5 + s * 0.49) * 0.25,
            ((id / 4) as f32 + 0.976 - 0.96 * t) * 0.25,
        ];
        mesh.vertices.push(Vertex {
            position: p,
            normal,
            uv,
            tangent: tangent_frame(normal, side, -1.),
            wind: [0., 0.2 * t],
        });
    };
    if lod == 0 {
        // Fold one projected spray around its own axis. Let the discrete
        // outer needles break the profile on both sides of this core.
        for t in [0., 1.] {
            v(-1., t, -0.22 + 0.30 * t);
            v(0., t, 0.);
            v(1., t, -0.43 + 0.23 * t);
        }
        for j in [0, 1, 3, 1, 4, 3, 1, 2, 4, 2, 5, 4] {
            mesh.indices.push(first + j);
        }
    } else {
        v(-1., 0., -0.12);
        v(1., 0., 0.07);
        v(0.9, 0.93, -0.24);
        v(-0.83, 1., 0.12);
        v(0., 0.47, 0.24);
        for j in [0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4] {
            mesh.indices.push(first + j);
        }
    }
}
pub(super) fn reduced(
    form: &flush::Form,
    cedar: bool,
    lod: usize,
    controls: &mut Vec<[f32; 12]>,
) -> Mesh {
    let mut mesh = Mesh::default();
    for (j, twig) in form.twigs.iter().enumerate() {
        if cedar {
            if lod == 1 && j % 3 == 1 {
                continue;
            }
            scaly_tip(&mut mesh, twig, lod);
            if lod == 1 {
                continue;
            }
        }
        let step = if cedar {
            10
        } else if lod == 0 {
            1
        } else {
            3
        };
        for blade in twig.leaves.iter().step_by(step) {
            if lod == 0 {
                let [x, y, z] = blade.base.to_array();
                let [a, b, c] = blade.span.to_array();
                let [u, v, w] = blade.right.to_array();
                controls.push([
                    x,
                    y,
                    z,
                    blade.roll,
                    a,
                    b,
                    c,
                    blade.arch,
                    u,
                    v,
                    w,
                    blade.cell as f32,
                ]);
            }
            blade.emit(&mut mesh, 1., cedar, lod);
        }
    }
    mesh
}

struct Crown<'a> {
    design: &'a Design,
    forms: &'a [flush::Form],
    lod: usize,
}
impl Crown<'_> {
    fn foliage(&self, mesh: &mut Mesh, wood: &mut Mesh, cluster: &flush::Flush, anchor: Vec3) {
        let d = self.design;
        let lod = self.lod;
        let f = cluster.fan;
        let cedar = d.species == Species::Sugi;
        // If the parent was shortened or skipped, bridge only the gap
        // to the original bud. No lateral or leaf has to be stretched.
        if lod > 0 {
            twig(
                wood,
                anchor,
                f.base,
                d.shoot_span() * 0.029,
                d.height_m,
                true,
            );
        }
        twig(
            wood,
            f.base,
            f.tip,
            d.shoot_span() * [0.0125, 0.016, 0.025][lod],
            d.height_m,
            lod > 0,
        );
        for (i, s) in cluster.shoots.iter().enumerate() {
            let node = f.base + (f.tip - f.base) * s.node;
            if lod == 2 && !cedar {
                // Four independent leaves, chosen from the first thinning.
                // One cluster per shoot means a continuous density field as
                // opposed to stretching a branch image over several shoots.
                let shape = &self.forms[s.form];
                let size = if d.species == Species::Yamatsutsuji {
                    1.89
                } else {
                    2.247
                };
                twig(wood, node, s.tip, d.shoot_span() * 0.016, d.height_m, true);
                for j in 0..4 {
                    let branch = &shape.twigs[(j + s.form) % shape.twigs.len()];
                    let k = 3 * ((i + j + s.tone) % branch.leaves.len().div_ceil(3));
                    branch.leaves[k].small(mesh, s, d.height_m, size);
                }
                continue;
            }
            if lod == 2 {
                // Coarse leaves form folded, tapered groups, anchored to surviving
                // axes of the original plant. Each lobe retains its own roll.
                // Five different azimuths along one cycle of phyllotaxis.
                // Lateral twigs keep their span when a terminal shoot is
                // shortened near the leader. Thin only the spreading fans.
                let span = d.shoot_span();
                if f.span > span * 1.10
                    && !matches!(i % 13, 0 | 1 | 3 | 7 | 10)
                    && (f.span > span * 1.70 || !matches!(i % 13, 2 | 6 | 9))
                {
                    continue;
                }
                let size = f.span * 1.41;
                let base = node + (s.base - node) * 0.22;
                if (base - node).length() > 0.018 {
                    twig(wood, node, base, 0.006, d.height_m, true);
                }
                Spray {
                    base,
                    tip: s.tip,
                    side: s.side,
                    up: s.outward,
                    width: size.min(((s.tip - base).length() * 1.90).max(0.75 * span)),
                    cell: 8 + s.tone,
                    seed: mix(f.seed ^ (1337 + i as u64)),
                }
                .emit(mesh, d.height_m);
                continue;
            }
            let r = d.shoot_span();
            twig(wood, node, s.tip, r * 0.0089, d.height_m, lod > 0);
            if !cedar {
                for branch in self.forms[s.form].twigs.iter().skip(1) {
                    twig(
                        wood,
                        s.pose.point(branch.base),
                        s.pose.point(branch.tip),
                        r * 0.0036,
                        d.height_m,
                        lod > 0,
                    );
                }
            }
        }
    }
}
pub(super) fn build(original: &Original, lod: usize) -> Result<Level, Error> {
    let d = &original.design;
    let tree = &original.tree;
    let mut wood = Mesh::default();
    let anchors = sweep::bake(&mut wood, d, tree, lod);
    let mut leaves = Mesh::default();
    let crown = Crown {
        design: d,
        lod,
        forms: &original.forms,
    };
    for f in &original.clusters {
        crown.foliage(&mut leaves, &mut wood, f, anchors[f.fan.anchor]);
    }
    sashiko_vegetation::model::validate(&wood)?;
    if lod == 2 {
        sashiko_vegetation::model::validate(&leaves)?;
    }
    Ok(Level {
        wood: wood.into(),
        foliage: leaves.into(),
    })
}
