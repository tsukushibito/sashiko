use super::*;

// Each stem has a shared root and its own bending joint. A single palette
// is applied to all painted parts, including leaves and stamens.
const HEADS: [(Vec3, f32, Vec3); 9] = [
    (vec3(-0.92, 2.59, 0.16), 0.39, vec3(-0.2, 0.35, 1.)),
    (vec3(-0.12, 2.31, 0.31), 0.33, vec3(0.43, 0.15, 0.86)),
    (vec3(-1.62, 2.19, -0.14), 0.276, vec3(-0.82, 0.24, 0.72)),
    (vec3(-0.19, 2.94, -0.39), 0.25, vec3(0.27, 0.72, 0.5)),
    (vec3(-1.39, 2.88, -0.52), 0.17, vec3(-0.33, 0.9, 0.19)),
    (vec3(0.56, 2.01, -0.23), 0.25, vec3(0.76, 0.36, 0.55)),
    (vec3(-1.01, 1.93, 0.51), 0.216, vec3(-0.28, -0.15, 1.)),
    (vec3(-1.94, 1.83, 0.06), 0.111, vec3(-0.95, 0.15, 0.35)),
    (vec3(0.24, 2.62, -0.4), 0.119, vec3(0.7, 0.68, 0.23)),
];
pub const JOINTS: usize = HEADS.len() + 1;
const ROOT: Vec3 = vec3(-0.58, 1.32, -0.12);
pub fn weights(i: usize, p: Vec3) -> JointWeights {
    let arm = HEADS[i].0 - ROOT;
    let w = ((p - ROOT).dot(arm) / arm.length_squared()).clamp(0., 1.);
    JointWeights {
        joints: [0, (i + 1) as u16, 0, 0],
        weights: [1. - w, w, 0., 0.],
    }
}
pub fn wind(t: f32) -> PipelineResult<[Transform; JOINTS]> {
    let mut pose = [Transform::IDENTITY; JOINTS];
    for (k, joint) in pose[1..].iter_mut().enumerate() {
        let phase = k as f32 * 1.71;
        let angle = 0.044 * (t * (0.5 * PI) + phase).sin() + 0.023 * (t * PI + phase).sin();
        let rot = Mat4::from_rotation_z(angle)
            * Mat4::from_rotation_x(0.025 * (t * (0.5 * PI) + phase).cos());
        let mat = Mat4::from_translation(ROOT) * rot * Mat4::from_translation(-ROOT);
        *joint = Transform::new(std::array::from_fn(|i| mat.row(i).to_array()))?;
    }
    Ok(pose)
}

fn petals(m: &mut Model, i: usize, center: Vec3, r: f32, axis: Vec3) {
    let w = axis.normalize();
    let x = Vec3::Y.cross(w).normalize();
    let y = w.cross(x);
    let (light, dark, n) = match i {
        0 | 2 => (("vermilion", 0xff4730), ("crimson", 0xb01c37), 7),
        1 | 4 => (("rose", 0xff9385), ("carmine", 0xe04252), 8),
        6 => (("ivory", 0xfff6d5), ("shell", 0xf6cab3), 9),
        _ => (("lemon", 0xffd648), ("saffron", 0xf48b22), 10),
    };
    if i >= 7 {
        m.bloom(i, "buds", 0x729143)
            .bead(center, Vec3::splat(r * 0.66), 12);
        m.bloom(i, light.0, light.1)
            .bead(center + w * r * 0.63, Vec3::splat(r * 0.53), 12);
        return;
    }
    for layer in 0..2 {
        let (name, c) = if layer == 1 { light } else { dark };
        let p = m.bloom(i, name, c);
        for petal in 0..n {
            let phase = petal as f32 * TAU / n as f32 + i as f32 * 1.13 + layer as f32 * 0.384;
            let dir = x * phase.cos() + y * phase.sin();
            let side = dir.cross(w);
            let s = phase * 4.8;
            let l = layer as f32;
            let length = 1. + 0.105 * s.sin() - 0.16 * l;
            p.patch(9, 7, |u, v| {
                let q = 2. * u - 1.;
                let scallop = (q * 9. + s).sin();
                let radial = 0.09 + v * (length - 0.08 - 0.12 * q * q + 0.029 * scallop);
                let cross = q
                    * (0.07 + 0.52 * (PI * (v * 0.91 + 0.015)).sin().powf(0.65))
                    * (7. / n as f32);
                let cup = 0.15 * (PI * v).sin()
                    + v * v * (0.13 + 0.13 * s.cos())
                    + 0.13 * q * q * v
                    + 0.045 * v * scallop
                    + 0.06 * q * v
                    + 0.095 * l;
                center + r * (dir * radial + side * cross + w * cup)
            })
        }
    }
    let core = center + w * (r * 0.245);
    m.bloom(i, "umber", 0x542237)
        .bead(core, Vec3::splat(0.165 * r), 12);
    for j in 0..24 {
        let a = j as f32 * 2.39996;
        let d = ((j + 1) as f32 / 24.).sqrt();
        let p = core + r * ((x * a.cos() + y * a.sin()) * d * 0.242 + w * (0.193 - 0.071 * d));
        let (name, c) = if j % 4 == 0 {
            ("pollen-light", 0xffeb83)
        } else {
            ("pollen", 0xf3a523)
        };
        m.bloom(i, name, c).bead(p, Vec3::splat(r * 0.043), 6);
    }
}

pub(super) fn bouquet(m: &mut Model) {
    for (i, (head, r, axis)) in HEADS.into_iter().enumerate() {
        let phase = i as f32 * 3.61;
        let bow = vec3(0.138 * phase.sin(), 0.12, 0.063 * phase.cos());
        let base = ROOT + vec3(0.095 * phase.cos(), -0.18, 0.106 * phase.sin());
        m.bloom(i, "stems", 0x486944).stalk(base, head, bow, 0.014);
        petals(m, i, head, r, axis);
        for k in 0..4 {
            let v = 0.32 + 0.128 * k as f32;
            let p = base.lerp(head, v) + bow * (4. * v * (1. - v));
            let a = phase + 2.55 * k as f32;
            let dir = vec3(a.sin(), 0.32 + 0.51 * (2. * a).cos(), 0.55 * a.cos()).normalize();
            let side = dir.cross(vec3(0.15, 0.23, 1.)).normalize();
            let (name, c) = match (k + i) % 3 {
                0 => ("sage", 0x64926d),
                1 => ("juniper", 0x205957),
                _ => ("olive", 0x749331),
            };
            m.bloom(i, name, c).patch(6, 10, |u, t| {
                let l = (PI * t).sin().max(0.);
                let q = 2. * u - 1.;
                p + dir * (t * (0.36 + 0.13 * a.sin()))
                    + side * (q * 0.078 * l)
                    + Vec3::Y * (0.105 * l - 0.05 * t * t)
                    + Vec3::Z * (0.027 * q.abs() * l)
            })
        }
    }
    for (i, tip) in [
        (3, vec3(0.86, 2.59, -0.38)),
        (2, vec3(-2.17, 2.47, -0.36)),
        (0, vec3(-0.89, 3.15, -0.44)),
    ] {
        let bow = vec3((tip.x - ROOT.x) * 0.098, 0.14, 0.);
        m.bloom(i, "stems", 0x486944)
            .stalk(ROOT - Vec3::Y * 0.16, tip, bow, 0.008);
        for j in 0..10 {
            let a = j as f32 * 2.39;
            let v = 0.77 + 0.022 * j as f32;
            let p = (ROOT - Vec3::Y * 0.16).lerp(tip, v) + bow * (4. * v * (1. - v));
            let q = p + vec3(
                0.21 * a.sin(),
                0.061 + 0.105 * (a * 3.).sin(),
                0.12 * a.cos(),
            );
            m.bloom(i, "stems", 0x486944)
                .stalk(p, q, Vec3::Y * 0.009, 0.004);
            for k in 0..3 {
                let t = a + k as f32 * 2.1;
                m.bloom(i, "florets", 0xfaf6df).bead(
                    q + 0.021 * vec3(t.sin(), t.cos(), 0.),
                    Vec3::splat(0.022),
                    6,
                )
            }
        }
    }
}
