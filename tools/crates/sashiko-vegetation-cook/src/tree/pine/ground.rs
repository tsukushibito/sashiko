use super::*;
use wood::Ring;

/// A fixed piece of exposed granite makes the root contact repeatable
/// across seeds. Roots and the removable study ground sample one profile.
fn profile(x: f32, z: f32) -> (f32, f32) {
    let grain = |s: f32| bark::noise([x / s, z / s], 43, 43);
    let a = grain(39.);
    let b = grain(12.);
    let c = grain(3.);
    let rough = 0.055 * a + 0.021 * b + 0.006 * c;
    let berm = 0.108 * (1. - (x * x + z * z) * 0.31).max(0.);
    let edge = (x.hypot(1.17 * z) + 0.26 * a + 0.104 * b - 2.05).max(0.);
    let soil = 0.064 * (x * 1.2 + z * 0.43).sin() + rough - 0.088 + berm - edge.powi(2) * 0.41;
    let mut stone = -1.;
    for (dx, dz, rx, rz, h) in [
        (0.69, 0.33, 0.77, 0.64, 0.38),
        (-0.66, -0.39, 0.58, 0.57, 0.34),
        (0.12, 1.04, 0.41, 0.31, 0.24),
        (1.44, 0.81, 0.46, 0.46, 0.18),
        (-0.96, 0.84, 0.43, 0.36, 0.14),
    ] {
        let u = (x - dx + 0.06 * b) / rx;
        let v = (z - dz + 0.21 * (x - dx) + 0.041 * a) / rz;
        let edge = (0.86 * u.powi(4) + 0.82 * v.powi(4) + 0.46 * (u * v).powi(2)).sqrt();
        let y =
            h * (0.92 - 0.28 * edge - 0.50 * edge.powi(3)) - 0.094 + 0.05 * (v - u) + 1.15 * rough;
        if y > stone {
            stone = y;
        }
    }
    (soil, stone)
}
pub(super) fn height(x: f32, z: f32) -> f32 {
    let (soil, stone) = profile(x, z);
    soil.max(stone)
}

fn bed(model: &mut Model, surface: Surface) {
    let rock = surface == Surface::Granite;
    let mesh = model.mesh(surface);
    let n = if rock { 420 } else { 310 };
    for i in 0..=n {
        for j in 0..=n {
            let coord = |v| {
                let t = v as f32 * 2. / n as f32 - 1.;
                if rock {
                    t * 2.08
                } else {
                    2. * t + 10. * t.powi(7)
                }
            };
            let x = coord(j);
            let z = coord(i);
            let h = |a, b| {
                let (soil, stone) = profile(a, b);
                if rock { stone.max(-0.36) } else { soil }
            };
            let y = h(x, z).max(-0.65);
            let dx = Vec3::new(0.012, h(x + 0.006, z) - h(x - 0.006, z), 0.);
            let dz = Vec3::new(0., h(x, z + 0.006) - h(x, z - 0.006), 0.012);
            let normal = dz.cross(dx).normalize_or_zero();
            let p = Vec3::new(x, y, z);
            let uv = if rock {
                [x + y * 0.28, z - y * 0.39]
            } else {
                [x / 1.5, z / 1.5]
            };
            let mut v = vertex(p, normal, dx, uv, -1.);
            v.wind = [0.; 2];
            let k = mesh.vertices.len() as u32;
            mesh.vertices.push(v);
            if i > 0 && j > 0 && y > -0.61 && (!rock || y > -0.35) {
                join(mesh, k - 1, k - n - 2);
            }
        }
    }
}

struct Support<'a> {
    collars: &'a mut junction::Collars,
    height: fn(f32, f32) -> f32,
}

/// Smooth only the support that a woody root can bridge, preserving the
/// smaller cracks in the underlying specimen rock.
fn root(
    model: &mut Model,
    from: Ring,
    angle: f32,
    length: f32,
    id: u64,
    order: usize,
    bed: &mut Support<'_>,
) {
    let dir = flat(angle);
    let side = Vec3::Y.cross(dir);
    let steps = [140, 52, 24][order];
    let mut path = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let turn = signed(id, 1) * t * t * 0.23
            + (2. + unit(id, 2) * 3. + t * 11.).sin() * t * (1. - t) * 0.19;
        let p = from.p + (dir * t + side * turn) * length;
        let buttress = if order == 0 {
            0.12 + 0.88 * (t * 5.4).min(1.)
        } else {
            1.
        };
        let radius = from.r * (1. - t * 0.96).powf(1.26) * (1. + 0.09 * (t * 17.).cos()) * buttress;
        let ground = (bed.height)(p.x(), p.z());
        let y = ground + radius * (0.16 + 0.30 * (t * 13.).sin())
            - 0.18 * ((t - 0.74).max(0.) / 0.26).powi(2);
        let join = 1.
            - (1. - t * if order == 0 { 2.62 } else { 4.5 })
                .max(0.)
                .powi(2);
        path.push(Ring::new(
            Vec3::new(p.x(), from.p.y() + (y - from.p.y()) * join, p.z()),
            radius,
        ));
    }
    for _ in 0..steps / 5 {
        let mut prev = path[0].p;
        for i in 1..steps {
            let p = path[i].p;
            path[i].p = (prev + p * 2. + path[i + 1].p) * 0.25;
            prev = p;
        }
    }
    // A steep stone lip can drop away even on a smoothed path. Limit
    // bridging to a fraction of the local thickness and bury the tips.
    for (i, r) in path.iter_mut().enumerate().skip(1) {
        let f = i as f32 / steps as f32;
        let support = (bed.height)(r.p.x(), r.p.z());
        let allowance = (1. - f * if order == 0 { 2.62 } else { 4.5 })
            .max(0.)
            .powi(2)
            * (from.p.y() - support).max(0.);
        r.p[1] = r.p.y().min(support + 0.48 * r.r + allowance);
    }
    if order == 0 {
        bed.collars.attach(model, Surface::Root, &path, 56, id);
    } else {
        wood::tube(model, Surface::Root, &path, [18, 8][order - 1], id);
    }
    if order < 2 {
        for j in 0..3 {
            let s = seed(id, j + 10);
            let mut base = wood::sample(&path, 0.25 + j as f32 * 0.19 + unit(s, 9) * 0.10);
            base.r *= 0.64;
            let sign = if j == 1 { -1. } else { 1. };
            root(
                model,
                base,
                angle + sign * (0.39 + unit(s, 2) * 0.62),
                length * (0.32 + 0.26 * unit(s, 3)),
                s,
                order + 1,
                bed,
            );
        }
    }
}

pub(super) fn build(model: &mut Model, d: &Design, collars: &mut junction::Collars) {
    bed(model, Surface::Soil);
    bed(model, Surface::Granite);
    grow(model, d, &mut Support { collars, height });
}

/// Grow roots against a tangent plane before section frames, collars,
/// texture coordinates and lifted bark are computed. The display rocks
/// belong to the studio pedestal and have no equivalent in a meadow.
pub(super) fn field(model: &mut Model, d: &Design, collars: &mut junction::Collars) {
    grow(
        model,
        d,
        &mut Support {
            collars,
            height: |_, _| 0.,
        },
    );
}

fn grow(model: &mut Model, d: &Design, support: &mut Support<'_>) {
    model.roots = Vec3::new(0.27, 0.43, 0.37);
    for i in 0..8 {
        let id = seed(d.seed, 1000 + i);
        let angle = TAU * (i as f32 + 0.29 * signed(id, 1)) / 8. + 0.17;
        let start = wood::stem(d, (0.54 + unit(id, 2) * 0.49) / d.height_m);
        let from = Ring::new(
            start.p + flat(angle) * start.r * 0.10,
            start.r * (0.32 + unit(id, 3) * 0.36),
        );
        root(
            model,
            from,
            angle,
            (1.55 + 1.12 * unit(id, 4)) * d.root_spread,
            id,
            0,
            support,
        );
    }
}
