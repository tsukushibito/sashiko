//! An imbricated bud and an open mature cone use the same helical layout.
//! Each scale has a concave face, convex back and turned, thickened lip.
use super::*;
use wood::Ring;

fn plate(mesh: &mut Mesh, origin: Vec3, axis: Vec3, size: f32, i: usize, id: u64, open: bool) {
    let n = if open { 54 } else { 17 };
    let s = seed(id, i);
    let f = (i as f32 + 0.55) / n as f32;
    let angle = i as f32 * 2.39996 + unit(s, 11) * 0.19;
    let out = radial(axis, angle);
    let side = axis.cross(out);
    let x = (f * (1. - f)).sqrt() * 2.;
    let span = size * if open { 0.37 } else { 0.195 } * (0.27 + 0.73 * x);
    let length = span * (1.13 - 0.38 * f + 0.11 * signed(s, 32));
    // The basal scales flare out. Near the apex they close around the
    // axis and the thick, exposed shields overlap in opposing spirals.
    let lift = size * (if open { 0.113 + 0.108 * f } else { 0.285 }) * (1. + 0.17 * signed(s, 33));
    let root = origin + axis * (size * f * if open { 0.81 } else { 0.73 });
    let width = if open {
        span * (0.379 + 0.038 * signed(s, 8))
    } else {
        span * 0.79
    };
    let color = if open {
        0.14 + unit(s, 42) * 0.44
    } else {
        0.54 + unit(s, 43) * 0.37
    };
    let radius = if open { 0.18 } else { 0.09 };
    let row = mesh.vertices.len() as u32;
    let across = if open { 8 } else { 4 };
    let along = if open { 7 } else { 3 };
    let pitch = across + 1;
    for face in 0..2 {
        let sign = if face == 0 { 1. } else { -1. };
        for j in 0..=along {
            let t = j as f32 / along as f32;
            let along_width = if open {
                (0.23 + t * 1.96 - t * t * 1.23).max(0.)
            } else {
                0.32 + 2.25 * t - 2.36 * t * t
            };
            for a in 0..=across {
                let u = a as f32 / across as f32 * 2. - 1.;
                let round = t - t.powi(3) * u * u * radius;
                let dist = if open {
                    round
                } else {
                    round * (1.55 - 0.86 * round)
                };
                let h = round * (0.77 + 0.23 * round) + u * u * 0.105 * t;
                let slope = side * (0.16 * u + 0.13 * signed(s, 15));
                let normal = (out * lift
                    - axis * (length * if open { 1. } else { 1.55 - 1.72 * round }))
                .normalize_or_zero();
                let ridge = if open {
                    let v = (t - 0.86).abs() * 4.15 + u.abs() * 0.74;
                    (1. - v).max(0.).powi(2)
                } else {
                    0.
                };
                let du = normal.cross(side);
                let n = (normal * sign
                    + slope
                    + side * (u * 0.21)
                    + (side * u.signum() * 0.27 + du * (t - 0.86) * 4.) * ridge)
                    .normalize_or_zero();
                let p = root
                    + out * (dist * length)
                    + side * (width * u * along_width)
                    + axis * (lift * h)
                    + normal * (width * sign * (0.068 + 0.042 * t + 0.21 * ridge));
                let shade = 0.065 + 0.86 * t + 0.033 * u * u - ridge * 0.14;
                let uv = [shade, color + u * 0.045];
                mesh.vertices.push(vertex(p, n, du, uv, -sign));
                let k = mesh.vertices.len() as u32 - 1;
                if j > 0 && a > 0 {
                    if face == 0 {
                        join(mesh, k - pitch - 1, k - 1);
                    } else {
                        join(mesh, k - 1, k - pitch - 1);
                    }
                }
            }
        }
    }
    let back = (along + 1) * pitch;
    for j in 0..along {
        let a = row + j * pitch;
        let b = a + across;
        mesh.indices.extend([
            a,
            a + pitch,
            a + back,
            a + back,
            a + pitch,
            a + back + pitch,
            b,
            b + back,
            b + pitch,
            b + pitch,
            b + back,
            b + back + pitch,
        ]);
    }
    for i in 0..across {
        let k = row + along * pitch + i;
        join(mesh, k, k + back);
    }
}
pub(super) fn bud(model: &mut Model, tip: Vec3, axis: Vec3, size: f32, id: u64) {
    let path = [
        Ring::new(tip, 0.0026),
        Ring::new(tip + axis * (size * 0.48), 0.0023),
        Ring::new(tip + axis * (size * 0.96), 0.0005),
    ];
    wood::tube(model, Surface::Scale, &path, 9, id);
    let mesh = model.mesh(Surface::Scale);
    for i in 0..17 {
        plate(mesh, tip, axis, size, i, id, false);
    }
}
pub(super) fn cone(id: u64) -> Shoot {
    let mut model = Model::default();
    let axis = Vec3::Z;
    let origin = axis * 0.008;
    let path = [
        Ring::new(Vec3::ZERO, 0.0027),
        Ring::new(origin, 0.0032),
        Ring::new(axis * 0.025, 0.005),
        Ring::new(axis * 0.050, 0.0012),
    ];
    wood::tube(&mut model, Surface::Scale, &path, 9, id);
    let mesh = model.mesh(Surface::Scale);
    for i in 0..54 {
        plate(mesh, origin, axis, 0.05, i, id, true);
    }
    Shoot {
        parts: model.parts,
        placements: Vec::new(),
        pairs: 0,
        bud: axis * 0.032,
    }
}
