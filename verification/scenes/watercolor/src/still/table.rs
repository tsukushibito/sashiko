use super::*;

fn porcelain(u: f32, y: f32, extra: f32) -> Vec3 {
    let a = u * TAU;
    let body = 0.285 + 0.255 * (-((y - 0.51) / 0.455).powi(2)).exp();
    let neck = 1. / (1. + ((y - 1.015) * 27.).exp());
    let lip = 0.034 * (-((y - 1.337) / 0.033).powi(2)).exp();
    let foot = 0.018 * (-((y - 0.04) / 0.026).powi(2)).exp();
    let r = 0.192 + (body - 0.192) * neck + lip + foot + extra + 0.002 * (9. * a + y * 2.).sin();
    VASE + vec3(a.sin() * r, y, a.cos() * r)
}

fn vase(m: &mut Model) {
    let china = m.paint("porcelain", 0xd5e4df);
    china.patch(96, 90, |u, v| porcelain(u, v * 1.35, 0.));
    china.patch(96, 5, |u, v| {
        porcelain(u, 1.35 + 0.011 * (v * PI).sin(), -0.032 * v)
    });
    china.patch(96, 18, |u, v| porcelain(u, 1.35 - 0.4 * v, -0.032));
    m.paint("throat", 0x293c4c).patch(56, 1, |u, v| {
        VASE + vec3((TAU * u).sin(), 0., (TAU * u).cos()) * 0.19 * (1. - v) + Vec3::Y * 1.04
    });
    let ink = m.paint("cobalt", 0x22568d);
    for (base, width) in [
        (0.06, 0.024),
        (0.116, 0.008),
        (0.762, 0.013),
        (0.81, 0.006),
        (1.186, 0.013),
        (1.289, 0.026),
        (1.338, 0.012),
    ] {
        ink.patch(100, 2, |u, v| {
            let y = base + v * width + 0.002 * (u * TAU * 6. + base).sin();
            porcelain(u, y, 0.0025)
        });
    }
    for k in 0..11 {
        let mid = k as f32 / 11.;
        let vine = |t: f32| mid + 0.011 * (t * PI * 1.65).sin();
        ink.patch(2, 22, |u, t| {
            porcelain(vine(t) + (u - 0.5) * 0.003, 0.16 + 0.55 * t, 0.002)
        });
        for j in 0..6 {
            let a = 0.08 + j as f32 * 0.135;
            let side = if j % 2 == 0 { -1. } else { 1. };
            ink.patch(6, 12, |u, t| {
                let angle = vine(a) + side * (0.027 * t + (u - 0.5) * 0.015 * (PI * t).sin());
                porcelain(angle, 0.16 + 0.55 * a + 0.14 * t, 0.003)
            });
        }
    }
}

fn linen(s: f32, t: f32, offset: f32) -> Vec3 {
    let p = s * 1.52 + 0.12 * t;
    let z = 2.55 - 4.1 * t;
    let y = 0.006
        + (0.035 * (20. * s + t * 5.).sin()
            + 0.025 * (9. * s - t * 3.).cos()
            + 0.012 * (29. * s).cos())
            * (1. - (s * 2. - 1.).abs()).max(0.)
        + 0.02 * (9. * t + 5. * s).sin();
    vec3(-2.81 + p + 0.18 * z, y.max(0.001) + offset, z)
}

fn fruit(m: &mut Model) {
    let pear = vec3(0.76, 0., -0.16);
    let stem = pear + vec3(-0.12, 1.01, 0.02);
    m.paint("pear", 0xb6bf48).patch(56, 40, |u, v| {
        let a = TAU * u;
        let b = PI * (v - 0.5) * 0.999;
        let y = 0.505 + 0.505 * b.sin();
        let r = 0.37
            * b.cos()
            * (1. + 0.13 * (a * 3. + 0.1).cos() * 0.22)
            * (1. - 0.52 * y + 0.21 * (y * TAU).sin());
        pear + vec3(r * a.sin() - 0.12 * y * y, y, r * a.cos() + 0.02 * y)
    });
    m.paint("twig", 0x623c2a).stalk(
        stem - Vec3::Y * 0.06,
        stem + vec3(0.074, 0.21, -0.07),
        vec3(-0.026, 0., 0.),
        0.022,
    );
    let orange = vec3(1.51, 0.31, 0.22);
    let small = vec3(0.29, 0.246, 0.7);
    for (p, r, name, c) in [
        (orange, 0.36, "tangerine", 0xf98223),
        (small, 0.284, "apricot", 0xf5a438),
    ] {
        m.paint(name, c).patch(56, 32, |u, v| {
            let a = TAU * u;
            let b = PI * (v - 0.5) * 0.999;
            let mut y = 0.91 * b.sin();
            if y > 0. {
                y -= 0.099 * y.powi(24);
            }
            let radius = b.cos() * (1. + 0.014 * (u * TAU * 10.).sin());
            p + r * vec3(a.sin() * radius, y, a.cos() * radius)
        });
        let top = p + Vec3::Y * (r * 0.812);
        m.paint("twig", 0x623c2a)
            .bead(top, vec3(0.05, 0.032, 0.05), 12);
        for k in 0..5 {
            let angle = k as f32 * TAU / 5.;
            let dir = vec3(angle.cos(), 0., angle.sin());
            let side = dir.cross(Vec3::Y);
            m.paint("citrus-leaf", 0x326844).patch(5, 8, |u, v| {
                top + dir * (0.1 * v)
                    + side * ((u - 0.5) * 0.055 * (PI * v).sin())
                    + Vec3::Y * (0.018 + 0.019 * v)
            });
        }
    }
    for (p, dir) in [
        (stem + vec3(0.047, 0.167, -0.045), vec3(0.42, -0.17, 0.07)),
        (orange + vec3(0., 0.3, 0.), vec3(0.46, -0.18, 0.03)),
        (vec3(0.83, 0.012, 0.71), vec3(0.42, 0.013, 0.3)),
        (vec3(-1.55, 0.043, 0.62), vec3(-0.36, 0.014, 0.11)),
    ] {
        let side = dir.cross(Vec3::Y).normalize();
        m.paint("citrus-leaf", 0x326844).patch(8, 18, |u, t| {
            let a = (u - 0.5) * (PI * t).sin();
            p + dir * t + side * (a * 0.185) + Vec3::Y * ((PI * t).sin() * 0.072 - 0.04 * a.abs())
        })
    }
}

fn fallen_petals(m: &mut Model) {
    // Two curls on the napkin and one fallen flower on the table.
    for (s, t, angle, r) in [(0.38, 0.43, 1.05_f32, 0.30), (0.60, 0.29, -0.44, 0.19)] {
        let p = m.paint("fallen", 0xe74643);
        p.patch(12, 12, |u, v| {
            let side = 2. * u - 1.;
            let dx = (v - 0.5) * r;
            let dy = r * side * 0.50 * (0.18 + 0.82 * (PI * v * 0.90).sin());
            let height = 0.006
                + 0.052 * side * side * v
                + 0.024 * (PI * v).sin()
                + 0.035 * (v * 8. + side).sin().abs() * v;
            linen(
                s + (dx * angle.cos() - dy * angle.sin()) / 1.52,
                t + (dx * angle.sin() + dy * angle.cos()) / 4.1,
                height,
            )
        });
    }
    m.paint("peach", 0xf78475).patch(12, 12, |u, v| {
        let side = u * 2. - 1.;
        vec3(
            -0.51 + v * 0.34 + side * 0.065,
            0.006 + 0.043 * side * side + 0.025 * (v * 7. + side).sin().abs(),
            0.70 + v * 0.14 + side * 0.12 * (PI * v * 0.91).sin(),
        )
    });
}

pub(super) fn make(m: &mut Model) {
    m.paint("backdrop", 0xe8e0c8)
        .patch(16, 12, |u, v| vec3(22. * u - 11., 12. * v - 2., -2.48));
    m.paint("walnut", 0xc18c60)
        .patch(26, 20, |u, v| vec3(14. * u - 7., -0.006, 5. - 7.55 * v));
    for j in -5..5 {
        m.paint("join", 0x885b43).mapped(
            8,
            1,
            |u, v| vec3(13. * u - 6.5, -0.003, j as f32 * 0.67 + 0.168 - 0.017 * v),
            |_, _, p| [(p.x + 7.) / 14., (5. - p.z) / 7.55],
        );
    }
    m.paint("linen", 0x9bbdc8)
        .patch(64, 54, |u, v| linen(u, v, 0.));
    for s in [0.044, 0.075, 0.098, 0.15, 0.81, 0.864, 0.89, 0.913, 0.952] {
        m.paint("stripe", 0x396089)
            .patch(4, 58, |u, v| linen(s + 0.011 * u, v, 0.0028));
    }
    vase(m);
    fruit(m);
    fallen_petals(m);
}
