//! Miscanthus sinensis. A crown owns several upright tillers. Each has
//! alternate leaves and may carry an open, one-sided panicle in autumn.
use super::{Axis, Collar, GrassSkeleton, Part, Plant, Site, TAU, Vec3, direction, mix, unit};
use crate::grass::Season;

// Slot 13 holds the dry leaf, 14 paired spikelets and 15 loose silk.
// The broader central ray represents the head in the far field.
pub(crate) const RACEME_TILE: u8 = 14;
pub(crate) const CENTRAL_WIDTH: f32 = 0.014;

pub(super) fn crown(g: &mut GrassSkeleton, s: Site, p: &Plant, season: Season, ambient: f32) {
    let key = mix(s.seed ^ p.seed.rotate_left(19));
    let yaw = TAU * unit(key, 0);
    let vigour = (0.85 + 0.28 * unit(key, 1))
        * s.growth
        * (0.5 + 0.5 * p.maturity)
        * (1. - 0.5 * s.pressure);
    for j in 0..p.nodes as u64 {
        let id = mix(key ^ mix(83 + j));
        let spread = ((j as f32 + 0.3) / p.nodes).sqrt();
        let az = yaw + 2.4 * j as f32 + (unit(id, 0) - 0.5) * 0.65;
        let radial = direction(az);
        let foot = s.pos + radial * (spread * 0.105 * vigour) + Vec3::Y * 0.0009;
        let size = vigour * (1.13 - 0.22 * spread + 0.24 * (unit(id, 1) - 0.5));
        let up = (Vec3::Y + radial * (0.25 * spread * spread) + direction(s.along) * s.pressure)
            .normalize_or_zero();
        let tip = foot + up * (11. * p.internode * size);
        let stem = Axis {
            curve: [foot, (foot + tip) * 0.5, tip],
            side: Vec3::Y.cross(radial),
            part: Part::Stem,
            collar: None,
            width: p.width * 0.54,
            tile: 13,
            seed: id,
            root: foot,
            origin: s.pos,
            plant: id,
            stiffness: p.stiffness,
            ambient,
            damage: 0.,
            twist: 0.,
            fold: 0.,
        };
        g.axes.push(stem);
        let plane = az + (unit(id, 3) - 0.5) * 1.9;
        for i in 0..11 {
            let seed = mix(id ^ mix(179 + i));
            let u = |k| unit(seed, k);
            let age = (i as f32 + u(1)) / 11.;
            let old = u(2) < p.straw * (0.06 + 2.7 * age.powi(3));
            let angle = plane + (i % 2) as f32 * TAU * 0.5 + age * 0.77 + (u(3) - 0.5) * 0.73;
            let out = (direction(angle)
                + radial * (0.58 * spread)
                + direction(s.along) * (s.pressure * 1.4))
                .normalize_or_zero();
            let side = Vec3::Y.cross(out);
            let ring = 11 - i as u8;
            let base = stem.point((ring as f32 - 0.5) / 11.);
            let length = p.length
                * size
                * (0.80 + 0.29 * u(4))
                * (1. - 0.45 * age.powi(3))
                * if old { 0.67 } else { 1. };
            // Young blades stand up. Older ones lift out of the sheath,
            // broaden the skirt and turn down towards the ground.
            let droop =
                (age + (u(5) - 0.5) * 0.32 + 0.42 * s.pressure + if old { 0.4 } else { 0. })
                    .clamp(0., 1.);
            let reach = 0.21 + 0.53 * droop.sqrt() + 0.13 * u(6);
            let rise = (0.84 - (0.55 + 0.65 * p.arch) * droop) * length;
            let end = base + out * (length * reach) + Vec3::Y * rise.max(0.009 - base.y());
            let ctrl = base
                + (up * (0.8 - 0.46 * droop)
                    + out * (0.04 + 0.14 * u(7))
                    + side * ((u(8) - 0.5) * 0.17))
                    * length;
            let tile = if old {
                13
            } else if age < 0.12 {
                8
            } else if age > 0.77 {
                12
            } else {
                9 + (u(9) * 3.) as u8
            };
            g.axes.push(Axis {
                curve: [base, ctrl, end],
                side,
                part: Part::Leaf,
                collar: Some(Collar {
                    tip,
                    diameter: stem.width,
                    ring,
                    sector: ((out.z().atan2(out.x()) * (6. / TAU)).round() as i32).rem_euclid(6)
                        as u8,
                }),
                width: p.width * (0.79 + 0.38 * u(10)),
                twist: p.twist * (u(11) - 0.5) * 4.,
                fold: p.fold * (0.5 + 0.75 * u(12)),
                damage: p.injury * age * u(14),
                tile,
                seed,
                ..stem
            });
        }
        if season == Season::Autumn && unit(id, 13) < p.bloom {
            panicle(g, p, stem, size, up, az);
        }
    }
}

fn panicle(g: &mut GrassSkeleton, p: &Plant, stem: Axis, size: f32, up: Vec3, az: f32) {
    let id = stem.plant;
    let start = stem.curve[2] + up * (p.length * size * (1.03 + 0.27 * unit(id, 15)));
    g.axes.push(Axis {
        part: Part::Culm,
        curve: [stem.root, (stem.root + start) * 0.5, start],
        tile: 11,
        width: stem.width * 0.51,
        ..stem
    });
    let length = p.plume * size * (0.88 + 0.22 * unit(id, 18));
    let lean = direction(az + (unit(id, 19) - 0.5) * 1.4);
    let side = Vec3::Y.cross(lean);
    let rays = 12 + (unit(id, 20) * 6.) as u64;
    for k in 0..rays {
        let seed = mix(id ^ mix(330 + k));
        let spread = k as f32 / rays as f32;
        let radial = direction(az + k as f32 * 2.4);
        let fan = lean * (0.32 + 0.27 * spread + 0.08 * unit(seed, 2)) + radial * (0.19 * spread);
        let ctrl = start + (up * 0.68 + fan * 0.19) * length;
        let end = start + (up * (0.90 - 0.47 * spread + 0.08 * unit(seed, 3)) + fan) * length;
        let branch = Axis {
            part: Part::Silk,
            tile: RACEME_TILE,
            // Adjacent seed order keeps culm and centre together when
            // a crowded landscape only admits a subset of distant blades.
            seed: if k == 0 { id } else { seed },
            curve: [start, ctrl, end],
            side: if k == 0 { side } else { Vec3::Y.cross(radial) },
            width: if k == 0 { CENTRAL_WIDTH } else { 0.011 },
            twist: 1.67 * (unit(seed, 1) - 0.5),
            ..stem
        };
        g.axes.push(branch);
        let hairs = (p.silk * if g.stand { 4. } else { 31. }).round() as u64;
        for h in 0..hairs {
            let key = mix(seed ^ mix(451 + h));
            let t = 0.13 + 0.84 * (h as f32 + unit(key, 0)) / hairs as f32;
            // Attach to the drawn segment. A point on the analytic curve
            // would miss its chord at macro distances.
            let count = crate::grass::mesh::divisions(&branch, g.stand).0 as f32;
            let row = (t * count).floor();
            let a = branch.point(row / count);
            let b = branch.point((row + 1.) / count);
            let origin = a + (b - a) * (t * count - row);
            let tangent = ((ctrl - start) * (1. - t) + (end - ctrl) * t).normalize_or_zero();
            let out = direction(az + h as f32 * 2.4);
            let extent = 0.007 + 0.008 * unit(key, 1);
            g.axes.push(Axis {
                seed: key,
                curve: [
                    origin,
                    origin + (tangent + out) * (extent * 0.43),
                    origin + (tangent + out * 0.45) * extent,
                ],
                side: Vec3::Y.cross(out),
                tile: 15,
                width: 0.0005 + 0.00065 * unit(key, 2),
                ..branch
            });
        }
    }
}
