use super::*;
use wood::{Ring, sample, tube};

/// A pine needle has a flatter face against its twin, and a convex back.
/// Sweep a tapered triangular section around a bent centreline. The two
/// needles leave the same short persistent sheath and gently twist apart.
fn needle(mesh: &mut Mesh, base: Vec3, dir: Vec3, face: Vec3, size: f32, shade: f32, id: u64) {
    let start = mesh.vertices.len() as u32;
    let turn = dir.cross(face).normalize_or_zero();
    let bend = Vec3::Y * (-0.08 - unit(id, 0) * 0.23)
        + turn * (0.18 * signed(id, 1))
        + face * (0.07 * signed(id, 2));
    let radius = (0.00054 + 0.00013 * unit(id, 3)) * (size / 0.095).clamp(0.76, 1.08);
    let roll = signed(id, 4) * 1.53;
    let mut prev = start;
    for (j, (t, scale)) in [(0., 0.78), (0.32, 1.), (0.66, 0.91), (0.92, 0.58)]
        .into_iter()
        .enumerate()
    {
        let axis = (dir + bend * (2. * t)).normalize_or_zero();
        let p = base + (dir + bend * t) * (size * t);
        let (sn, cs) = (t * roll).sin_cos();
        let across = axis.cross(face * cs + turn * sn).normalize_or_zero();
        let up = across.cross(axis);
        let ring = mesh.vertices.len() as u32;
        for (i, (x, y)) in [(0.92, -0.33), (0., 0.87), (-0.92, -0.33)]
            .into_iter()
            .enumerate()
        {
            let n = (across * x + up * y).normalize_or_zero();
            let pos = p + (across * x + up * y) * (radius * scale);
            mesh.vertices
                .push(vertex(pos, n, axis, [0.032 + 0.92 * t, shade], 1.));
            if j != 0 {
                let a = i as u32;
                let b = (a + 1) % 3;
                mesh.indices
                    .extend([prev + a, ring + a, prev + b, prev + b, ring + a, ring + b]);
            }
        }
        prev = ring;
    }
    let tip = base + (dir + bend) * size;
    let n = (dir + bend * 2.).normalize_or_zero();
    mesh.vertices.push(vertex(tip, n, turn, [0.968, shade], 1.));
    for a in 0..3 {
        mesh.indices
            .extend([prev + a, start + 12, prev + (a + 1) % 3]);
    }
}

fn sheath(mesh: &mut Mesh, a: Vec3, b: Vec3, axis: Vec3, side: Vec3, id: u64) {
    let start = mesh.vertices.len() as u32;
    let second = axis.cross(side);
    let shade = 0.13 + unit(id, 3) * 0.71;
    for (i, (p, r)) in [(a, 0.00123), (b, 0.00102)].into_iter().enumerate() {
        for k in 0..4 {
            let n = [side, second, -side, -second][k];
            let uv = [0.22 + i as f32 * 0.55, shade];
            mesh.vertices.push(vertex(p + n * r, n, axis, uv, -1.));
            if i == 1 {
                let j = start + k as u32;
                let next = start + (k as u32 + 1) % 4;
                mesh.indices.extend([j, next, j + 4, j + 4, next, next + 4]);
            }
        }
    }
}

fn pair(model: &mut Model, d: &Design, at: Ring, axis: Vec3, outward: Vec3, t: f32, id: u64) {
    let old = t < 0.34 && unit(id, 48) < d.old_fraction * 2.3;
    let angle = 1.26 - 0.60 * t + 0.39 * signed(id, 27) + if old { 0.37 } else { 0. };
    let dir = (axis * angle.cos() + outward * angle.sin()).normalize_or_zero();
    let side = radial(dir, TAU * unit(id, 9));
    let a = at.p + outward * (at.r * 0.48);
    let exit = a + dir * (0.0038 + 0.0024 * unit(id, 4));
    sheath(model.mesh(Surface::Scale), a, exit, dir, side, id);
    let size = 0.01 * d.needle_cm * (0.85 + 0.29 * unit(id, 33)) * (1. - 0.35 * t.powi(9));
    let shade = if old {
        0.86 + unit(id, 14) * 0.112
    } else {
        (0.10 + unit(id, 8) * 0.32 + t * 0.37).min(0.76)
    };
    let gap = 0.015 + unit(id, 46).powi(2) * 0.124;
    let mesh = model.mesh(Surface::Needle);
    for (i, sign) in [-1., 1.].into_iter().enumerate() {
        let forward = (dir + side * (sign * gap)).normalize_or_zero();
        needle(
            mesh,
            exit + side * (sign * 0.00042),
            forward,
            side * sign,
            size * (1. + signed(id, i as u64 + 8) * 0.065),
            shade,
            seed(id, i),
        );
    }
    model.counts.pairs += 1;
}

pub(super) fn variant(d: &Design, variant: usize) -> Shoot {
    let mut local = Model::default();
    let model = &mut local;
    let a = Vec3::ZERO;
    let dir = Vec3::Z;
    let id = seed(d.seed, 3100 + variant);
    let leader = variant < VARIANTS / 2;
    let size = (0.096 + 0.058 * unit(id, 7)) * if leader { 1. } else { 0.79 };
    let tip = a + dir * size + Vec3::Y * (size * 0.205);
    let path = [
        Ring::new(a, 0.0034),
        Ring::new(a + dir * (size * 0.51), 0.0028),
        Ring::new(tip, 0.0023),
    ];
    tube(model, Surface::Scale, &path, 6, id);
    let pairs =
        (d.density * (42. + unit(id, 53) * 29.) * if leader { 1. } else { 0.88 }).round() as usize;
    for j in 0..pairs {
        let s = seed(id, j + 40);
        let t = 0.08 + ((j as f32 + unit(s, 9) * 0.6) / pairs as f32).powf(0.75) * 0.89;
        let at = sample(&path, t);
        let axis = (dir + Vec3::Y * (0.44 * t)).normalize_or_zero();
        let outward = radial(axis, 2.39996 * j as f32 + unit(s, 39) * 0.21);
        pair(model, d, at, axis, outward, t, s);
    }
    scales::bud(
        model,
        tip,
        (dir + Vec3::Y * 0.45).normalize_or_zero(),
        0.013,
        id,
    );
    Shoot {
        parts: local.parts,
        placements: Vec::new(),
        pairs: local.counts.pairs,
        bud: tip,
    }
}

fn place(model: &mut Model, a: Vec3, dir: Vec3, id: u64, leader: bool) {
    let i = (mix(id) as usize % (VARIANTS / 2)) + if leader { 0 } else { VARIANTS / 2 };
    let shoot = &mut model.shoots[i];
    let (s, c) = (signed(id, 10) * 0.64).sin_cos();
    let across = Vec3::Y.cross(dir).normalize_or_zero();
    let x = across * c + dir.cross(across) * s;
    let y = dir.cross(x);
    let scale = 1. + signed(id, 9) * 0.086;
    let placement = Placement {
        base: a,
        axes: [x * scale, y * scale, dir * (scale + signed(id, 5) * 0.12)],
    };
    shoot.placements.push(placement);
    model.topology.tip(i, placement);
    model.counts.pairs += shoot.pairs;
    model.counts.shoots += 1;
    let tip = placement.point(shoot.bud);
    // Choose a camera-facing terminal with the least foreground foliage.
    if leader && tip.z() > model.bud.z() {
        model.bud = tip;
        model.branch = a;
    }
}

pub(super) fn spray(model: &mut Model, d: &Design, path: &[Ring], bearing: f32, id: u64) {
    model.topology.spray(path[0].p);
    let n = 3 + (unit(id, 17) * 2.45) as usize;
    if unit(id, 1) < 0.041 * d.cones {
        let p = sample(path, 0.44).p;
        let axis = (flat(bearing + signed(id, 44)) * 0.61 - Vec3::Y).normalize_or_zero();
        let size = 0.04 + unit(id, 91) * 0.018;
        let cone = &mut model.shoots[VARIANTS + (mix(id) as usize % CONE_VARIANTS)];
        let x = radial(axis, unit(id, 22) * TAU);
        let y = axis.cross(x);
        let placement = Placement {
            base: p,
            axes: [x, y, axis].map(|a| a * (size / 0.05)),
        };
        let tip = placement.point(cone.bud);
        cone.placements.push(placement);
        if model.cone.is_none_or(|v| v.z() < tip.z()) {
            model.cone = Some(tip);
        }
        model.counts.cones += 1;
    }
    for j in 0..n {
        let s = seed(id, j + 831);
        let leader = j == 0;
        let angle = if leader {
            bearing
        } else {
            bearing + (1. + signed(s, 2) * 0.66) * if j % 2 == 1 { 1. } else { -1. }
        };
        let t = if leader {
            1.
        } else {
            1.03 - j as f32 * 0.168 + signed(s, 22) * 0.09
        };
        let dir = (flat(angle) + Vec3::Y * (0.72 + signed(s, 7) * 0.65)).normalize_or_zero();
        place(model, sample(path, t).p, dir, s, leader);
    }
}
