//! Bake the stem and branch sweeps from the persistent skeleton.
use super::*;

// A fork is an attachment point, so the sweep must pass through every
// original node. Blend the directions on either side of a node, using the
// chord length of this span for both speeds. A short internode next to a
// long one cannot acquire an overshoot proportional to its neighbour.
fn curved(axis: &impl Fn(usize) -> Vec3, end: usize, count: usize, t: f32) -> (Vec3, Vec3) {
    let p = axis(end - 1);
    let q = axis(end);
    let delta = q - p;
    let forward = facing(delta, Vec3::Y);
    let turn = |v| facing(facing(v, forward) + forward, forward);
    // The first span comes straight out of the oblique collar.
    let from = if end == 2 {
        facing(p - axis(0), forward)
    } else {
        turn(p - axis(end - 2))
    };
    let to = turn(axis((end + 1).min(count)) - q);
    if t == 1. {
        return (q, to);
    }
    let len = delta.length();
    let u = 1. - t;
    let center = p + delta * (t * t * (1. + 2. * u)) + (from * u - to * t) * (len * u * t);
    let slope = forward * (6. * u * t) + from * (u * (1. - 3. * t)) + to * (t * (3. * t - 2.));
    (center, facing(slope, forward))
}

#[derive(Debug, PartialEq)]
struct Contact {
    distance: f32,
    normal: Vec3,
    uv: [f32; 2],
}

// The parent may lean, taper and carry ridges. Trace just its baked
// triangles along the first internode so the fillet inherits the actual
// bark normal at the seam. For an almost parallel limb or an open leader
// tip the parent envelope supplies a bounded fallback.
fn crossing(wood: &Mesh, stem_end: usize, start: Vec3, along: Vec3, limit: f32) -> Option<Contact> {
    let mut best = limit;
    let mut hit = None;
    for tri in wood.indices[..stem_end].as_chunks::<3>().0 {
        let [a, b, c] = tri.map(|i| &wood.vertices[i as usize]);
        let e = b.position - a.position;
        let f = c.position - a.position;
        let p = along.cross(f);
        let det = e.dot(p);
        if det.abs() < 1e-10 {
            continue;
        }
        let delta = start - a.position;
        let u = delta.dot(p) / det;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = delta.cross(e);
        let v = along.dot(q) / det;
        if v < 0. || u + v > 1. {
            continue;
        }
        let t = f.dot(q) / det;
        if t < 0. || t >= best {
            continue;
        }
        let normal = a.normal * (1. - u - v) + b.normal * u + c.normal * v;
        if normal.dot(along) > 0. {
            best = t;
            hit = Some(Contact {
                distance: t,
                normal: facing(normal, along),
                uv: std::array::from_fn(|k| a.uv[k] * (1. - u - v) + b.uv[k] * u + c.uv[k] * v),
            });
        }
    }
    hit
}

pub(super) fn bake(wood: &mut Mesh, d: &Design, tree: &Scaffold, lod: usize) -> Vec<Vec3> {
    let mut sweep = Sweep {
        d,
        tree,
        lod,
        stem_end: 0,
        anchors: tree.bones.iter().map(|b| b.tip).collect(),
    };
    for &l in &tree.limbs {
        sweep.append(wood, l);
    }
    sweep.anchors
}

struct Sweep<'a> {
    stem_end: usize,
    d: &'a Design,
    tree: &'a Scaffold,
    lod: usize,
    /// Attachment points on the reduced parent centre lines.
    anchors: Vec<Vec3>,
}

impl Sweep<'_> {
    fn append(&mut self, wood: &mut Mesh, l: Limb) {
        if l.root {
            return;
        }
        let cedar = self.d.species == Species::Sugi;
        let thin = l.order > 1 || (l.order > 0 && cedar);
        let (sides, step) = if l.order == 0 {
            [(160, 1), (40, 2), (6, if cedar { 4 } else { 2 })][self.lod]
        } else if cedar {
            // A cedar branch sags before its leader rises. Keep the same
            // bend in the two reductions, even on the side away from view.
            [(6, 1), (3, 3), (3, 3)][self.lod]
        } else if l.order == 2 {
            // Keep the elbow and the actual insertion of every lateral. A
            // single ribbon to the first bud used to cut across the fork.
            [(6, 1), (3, 1), (3, 2)][self.lod]
        } else {
            // Reduce the circumference first: skipping growth intervals
            // straightens the silhouette, especially in an open crown.
            [(16, 1), (6, 1), (3, 1)][self.lod]
        };
        let bones = &self.tree.bones[l.start..l.start + l.count];
        let stem = l.order == 0;
        let root = self.d.diameter_cm * 0.005;
        let skirt = stem && self.lod < 2;
        let start = if skirt {
            Vec3::Y * (root * 1.05).min(bones[0].tip.y() * 0.64)
        } else {
            bones[0].parent.map_or(l.base, |i| self.anchors[i])
        };
        let axis = |i: usize| if i == 0 { start } else { bones[i - 1].tip };
        let rings = l.count.div_ceil(step);
        let mut du = Vec3::X;
        let mut uv = 0.;
        let mut prev = start;
        // A full turn repeats on a material seam. Small limbs keep a
        // single continuous chart, rather than stretching it lengthwise.
        let repeat = if stem {
            (TAU * l.radius / 1.15).round().max(1.)
        } else {
            (TAU * l.radius / 0.82).min(1.)
        };
        let mut origin = unit(bones[0].id, 133);
        let mut offset = unit(bones[0].id, 25);
        // An oblique branch enters the stem at a different distance
        // on each side. Sweep a collar between the parent cylinder and
        // the branch, extending its inner ring under the bark.
        let joint = if !thin && self.lod < 2 && l.order == 1 {
            let (up, size) = if let Some(parent) = bones[0].parent {
                let stem = &self.tree.bones[parent];
                let prev = stem.parent.map_or(Vec3::ZERO, |p| self.tree.bones[p].tip);
                (facing(stem.tip - prev, Vec3::Y), stem.radius)
            } else {
                (Vec3::Y, self.tree.limbs[0].radius * 0.89)
            };
            Some((up, size))
        } else {
            None
        };
        // Keep the seam in the upper crotch. The angular coordinate on
        // the underside then runs in the same direction as the trunk.
        // Match phase at the insertion without morphing two UV charts
        // of different topology, which would fold the grain at the seam.
        if let Some((up, _)) = joint {
            du = up;
            let first = axis(1) - start;
            if let Some(hit) = crossing(
                wood,
                self.stem_end,
                start,
                facing(first, Vec3::Y),
                first.length(),
            ) {
                offset = hit.uv[0] - repeat * 0.5;
                origin = hit.uv[1] + hit.distance / 0.82;
            }
        }
        let added = if joint.is_some() { 3 } else { 0 };
        // Beyond the collar, match the LOD 1 curve on the large boughs.
        // A chord between knot positions alone still has hard corners.
        let splits = if joint.is_some() {
            [4, 2][self.lod]
        } else if (!cedar && l.order == 1)
            || (self.lod == 0 && l.order == 2 && self.d.species != Species::Sugi)
        {
            2
        } else {
            1
        };
        let stations = (0..=rings + added).flat_map(|index| {
            let station = index.saturating_sub(added);
            let n = if station <= 1 { 1 } else { splits };
            (1..=n).map(move |k| (station, k as f32 / n as f32))
        });
        for (ring, (station, t)) in stations.enumerate() {
            let i = (station * step).min(l.count);
            let j = station.saturating_sub(1) * step;
            let (center, tangent) = if splits > 1 && i > 1 {
                curved(&axis, i, l.count, t)
            } else if splits > 1 {
                (axis(i), facing(axis(1) - start, Vec3::Y))
            } else {
                (
                    axis(i),
                    facing(axis((i + step).min(l.count)) - axis(j), Vec3::Y),
                )
            };
            if i > 0 {
                if splits == 1 {
                    for k in j..i {
                        self.anchors[l.start + k] =
                            prev + (center - prev) * ((k + 1 - j) as f32 / (i - j) as f32);
                    }
                }
                uv += (center - prev).length() / if stem { 1.30 } else { 0.82 };
            }
            du = facing(du - tangent * tangent.dot(du), radial(tangent, 0.));
            let dv = tangent.cross(du);
            let radius = if i == 0 {
                l.radius
                    * if skirt {
                        0.86
                    } else if stem {
                        1.
                    } else {
                        1.29
                    }
            } else if t < 1. {
                let a = bones[i - 2].radius;
                a + (bones[i - 1].radius - a) * t
            } else {
                bones[i - 1].radius
            };
            let flare = (1. - center.y().max(0.) / (l.radius * 4.5)).clamp(0., 1.);
            let row = wood.vertices.len() as u32;
            for s in 0..=sides {
                let t = s as f32 / sides as f32;
                let angle = TAU * (s % sides) as f32 / sides as f32;
                let (sin, cos) = angle.sin_cos();
                let n = du * cos + dv * sin;
                let across = dv * cos - du * sin;
                let ribs = if stem {
                    let a = angle * 7. + center.y() * 0.24 + origin * TAU;
                    let k = 0.023 + 0.12 * flare;
                    (
                        1. + k * a.cos() + 0.034 * (angle * 3. + uv).cos(),
                        k * 4.8 * a.sin(),
                    )
                } else {
                    (1., 0.)
                };
                let embed = if stem && !skirt && i == 0 {
                    l.radius * 0.69
                } else {
                    0.
                };
                let mut p = center + n * (radius * ribs.0) - tangent * embed;
                let mut normal = facing(n + across * ribs.1 + tangent * (0.04 + flare * 0.22), n);
                let mut chart = [offset + t * repeat, origin - uv + embed];
                if let Some((up, size)) = joint.filter(|_| i == 0) {
                    let a = tangent - up * tangent.dot(up);
                    let r = l.radius * [1.55, 1.40, 1.16, 1.025][ring];
                    let b = (n - up * n.dot(up)) * r;
                    let k = a.dot(a).max(1e-4);
                    let v = b.dot(a);
                    let wall = (-v + (v * v + k * (size * size - b.dot(b))).max(0.).sqrt()) / k;
                    let span = (axis(1) - center).length();
                    let max = span * 0.62;
                    let start = center + n * r;
                    let hit = crossing(wood, self.stem_end, start, tangent, max);
                    let (distance, bark) = match &hit {
                        Some(c) => (c.distance, c.normal),
                        None => {
                            let d = wall.clamp(0., max);
                            (d, facing(a * d + b, n))
                        }
                    };
                    let extension = l.radius.min(span * 0.255);
                    let shift = (distance + extension * [-0.36, 0.029, 0.23, 1.][ring]).max(0.);
                    p = start + tangent * shift;
                    let mix = [0., 0.045, 0.54, 0.95][ring];
                    normal = facing(bark * (1. - mix) + normal * mix, n);
                    chart[1] -= shift / 0.82;
                    let tilt = up.dot(tangent);
                    let roll = (1. - tilt).clamp(0., 1.2);
                    chart[1] -= cos * roll * extension * 0.93;
                }
                let p_height = (p.y() / self.d.height_m).clamp(0., 1.);
                wood.vertices.push(Vertex {
                    position: p,
                    normal,
                    uv: chart,
                    tangent: tangent_frame(normal, across, -1.),
                    wind: [p_height * p_height, 0.],
                });
                if s > 0 && ring > 0 {
                    let b = row + s as u32;
                    let a = b - (sides + 1) as u32;
                    wood.indices.extend([a - 1, a, b, b, b - 1, a - 1]);
                }
            }
            if !stem && i == l.count && t == 1. && self.lod == 0 {
                let cap = wood.vertices.len() as u32;
                wood.vertices.push(Vertex {
                    position: center + tangent * radius,
                    normal: tangent,
                    uv: [offset, origin - uv - radius / 0.82],
                    tangent: tangent_frame(tangent, du, -1.),
                    wind: [(center.y() / self.d.height_m).clamp(0., 1.).powi(2), 0.],
                });
                for j in 0..sides as u32 {
                    wood.indices.extend([row + j, row + j + 1, cap]);
                }
            }
            prev = center;
        }
        if skirt {
            self.stem_end = wood.indices.len();
            foot::sweep(wood, self.tree, sides, [40, 12][self.lod], root);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_preserves_the_bark_sweeps_but_replaces_the_twig_strips() {
        use sashiko_vegetation::{
            cooked::woodland::volume,
            model::{Canopy, GUTTER},
        };
        for species in Species::ALL {
            let d = species.design();
            let original = Original::generate(&d, || false).unwrap();
            let mut scaffold = Mesh::default();
            bake(&mut scaffold, &d, &original.tree, 2);
            let level = mesh::build(&original, 2).unwrap();
            let canopy = Canopy {
                center: Vec3::Y * (d.height_m * 0.5),
                size: [d.crown_m * GUTTER, d.height_m * GUTTER],
                color: vec![0; Canopy::map_bytes()],
                normal_depth: vec![0; Canopy::map_bytes()],
                relief: Mesh::default(),
            };
            let shoots = original.clusters.iter().map(|f| f.shoots.len()).sum();
            let lobes = volume::build(&canopy, &level.wood, &level.foliage, shoots).unwrap();
            assert!(lobes.errors[0] > 0. && lobes.errors.windows(2).all(|e| e[1] > e[0]));
            if species != Species::Sugi {
                assert_eq!(lobes.leaves.indices.len(), 3 * shoots);
                for leaves in [&level.foliage, &lobes.leaves] {
                    for triangle in leaves.indices.as_chunks::<3>().0 {
                        let [a, b, c] = triangle.map(|i| leaves.vertices[i as usize]);
                        let face = (b.position - a.position).cross(c.position - a.position);
                        assert!(face.dot(a.normal + b.normal + c.normal) > 0., "{species:?}");
                    }
                }
                assert!(volume::build(&canopy, &level.wood, &level.foliage, shoots + 1).is_err());
            }
            assert_eq!(
                lobes.wood.vertices.len(),
                scaffold.vertices.len(),
                "{species:?}"
            );
            assert_eq!(lobes.wood, scaffold);
            assert!(lobes.wood.vertices.len() < level.wood.vertices.len());
            let [middle, far, skyline] = lobes.triangles();
            assert!(skyline < far);
            assert!(middle < level.triangles() && middle > far && far < 1_400);
            if species != Species::Sugi {
                for (mesh, small) in [
                    (&lobes.leaves, true),
                    (&lobes.distant, false),
                    (&lobes.skyline, false),
                ] {
                    assert!(mesh.vertices.iter().all(|v| {
                        let [u, w] = v.uv;
                        w >= 0.5 && (u >= 0.5) == small
                    }));
                }
            }
        }
    }

    #[test]
    fn reduced_broadleaf_sweeps_follow_the_original_elbows_and_attachment_points() {
        for species in [Species::Konara, Species::Arakashi, Species::Yamatsutsuji] {
            for design in species.design().habitats() {
                let tree = branches::grow(&design);
                let mut wood = Mesh::default();
                let anchors = bake(&mut wood, &design, &tree, 2);
                let mut offset = sashiko_vegetation::cooked::woodland::facets::stem(&wood)
                    .vertices
                    .len();
                for l in tree.limbs.iter().filter(|l| !l.root && l.order > 0) {
                    let stride = if l.order == 1 { 1 } else { 2 };
                    let parent = tree.bones[l.start].parent.unwrap();
                    let knots = &tree.bones[l.start..l.start + l.count];
                    let points = std::iter::once(anchors[parent])
                        .chain(knots.chunks(stride).map(|bones| bones.last().unwrap().tip));
                    for (index, p) in points.enumerate() {
                        if l.order == 1 && index >= 2 {
                            let at = |k: usize| {
                                if k == 0 {
                                    anchors[parent]
                                } else {
                                    knots[k - 1].tip
                                }
                            };
                            let mid = curved(&at, index, l.count, 0.5).0;
                            let row = &wood.vertices[offset..offset + 4];
                            let center = (row[0].position + row[1].position + row[2].position) / 3.;
                            assert!((center - mid).length() < 1e-5);
                            offset += 4;
                        }
                        let row = &wood.vertices[offset..offset + 4];
                        assert_eq!(row[0].position, row[3].position);
                        let center = (row[0].position + row[1].position + row[2].position) / 3.;
                        assert!((center - p).length() < 1e-5);
                        offset += 4;
                    }
                }
                assert_eq!(offset, wood.vertices.len());
                for f in &tree.fans {
                    assert!((anchors[f.anchor] - f.base).length() < 1e-5);
                }
            }
        }
    }

    #[test]
    fn curved_branches_preserve_forks_and_share_the_tangent_at_every_anchor() {
        let knots = [
            Vec3::ZERO,
            Vec3::X,
            Vec3::new(1.59, 0.27, 0.04),
            Vec3::new(1.75, 0.25, 0.06),
            Vec3::new(3.1, -0.5, 0.17),
        ];
        let point = |i: usize| knots[i];
        let mut tangent = Vec3::X;
        for i in 2..knots.len() {
            let curve = |t| curved(&point, i, knots.len() - 1, t);
            let (a, begin) = curve(0.);
            let (b, end) = curve(1.);
            assert_eq!((a, b), (knots[i - 1], knots[i]));
            assert!((begin - tangent).length() < 0.00001);
            let d = b - a;
            let mut prev = a;
            for j in 1..=4 {
                let (p, at) = curve(j as f32 * 0.25);
                assert!((p - prev).dot(d) > 0.);
                assert!((at.length() - 1.).abs() < 0.00001);
                prev = p;
            }
            let sag = (curve(0.5).0 - a).cross(d).length() / d.dot(d);
            assert!((0.001..0.12).contains(&sag), "{i} {sag}");
            tangent = end;
        }
    }

    #[test]
    fn collar_samples_the_exit_face_within_the_first_span() {
        let mut wood = Mesh::default();
        for position in [Vec3::X, Vec3::X + Vec3::Y, Vec3::X + Vec3::Z] {
            wood.vertices.push(Vertex {
                position,
                normal: (position + Vec3::X).normalize_or_zero(),
                uv: [position.y(), position.z()],
                tangent: tangent_frame(Vec3::X, Vec3::Y, -1.),
                wind: [0.; 2],
            });
        }
        wood.indices.extend([0, 1, 2]);
        let ray = |y, max| crossing(&wood, 3, Vec3::new(0., y, 0.25), Vec3::X, max);
        let Contact {
            distance: t,
            normal: n,
            uv,
        } = ray(0.25, 2.).unwrap();
        assert_eq!(uv, [0.25, 0.25]);
        assert_eq!(t, 1.);
        assert!((n.dot(n) - 1.).abs() < 1e-5 && n.y() > 0.1 && n.y() == n.z());
        assert_eq!(ray(0.9, 2.), None);
        assert_eq!(ray(0.25, 0.9), None);
        assert_eq!(crossing(&wood, 3, Vec3::X * 2., -Vec3::X, 2.), None);
    }
}
