//! Pi times the diffuse BRDF. Keep in sync with lighting/diffuse_brdf.hlsli.
use super::{optics::Sample, *};

fn eon_factor(mu: f32, spec: f32, rough: f32) -> f32 {
    const SIZE: usize = 33;
    static BALANCE: [u32; SIZE * SIZE] = include!(concat!(env!("OUT_DIR"), "/eon_balance.rs"));
    let [x, y] = [mu.sqrt(), spec].map(|x| x * (SIZE - 1) as f32);
    let [i, j] = [x, y].map(|v| (v as usize).min(SIZE - 2));
    let factor = |k: usize| {
        let word = BALANCE[k];
        let a = half::f16::from_bits(word as u16).to_f32();
        let b = half::f16::from_bits((word >> 16) as u16).to_f32();
        a + (b - a) * rough
    };
    let row = |k| {
        let index = k * SIZE + i;
        let a = factor(index);
        a + (factor(index + 1) - a) * (x - i as f32)
    };
    let a = row(j);
    a + (row(j + 1) - a) * (y - j as f32)
}

pub(super) fn response(
    model: DiffuseModel,
    rough: f32,
    s: &Sample,
    [nl, nv, nh, vh]: [f32; 4],
    fresnel: Vec3,
) -> Vec3 {
    let transmitted = Vec3::ONE - s.f0;
    let schlick = |mu: f32| (1. - mu).powi(5);
    match model {
        DiffuseModel::Lambert => (Vec3::ONE - fresnel) * s.diffuse,
        DiffuseModel::Burley2012 => {
            let edge = 2. * rough * vh * vh - 0.5;
            transmitted * s.diffuse * (1. + edge * schlick(nl)) * (1. + edge * schlick(nv))
        }
        DiffuseModel::Chan2018 => {
            let a2 = rough.powi(4).max(1e-8);
            let g = ((2. / a2 - 1.).log2() / 18.).clamp(0., 1.);
            let smooth = (1. - 0.75 * schlick(nv)) * (1. - 0.75 * schlick(nl));
            let h = vh + schlick(vh);
            let single = h + (smooth - h) * (2.2 * g - 0.5).clamp(0., 1.);
            let retro = ((34.5 * g - 59.) * g + 24.5)
                * vh
                * (-(73.2 * g - 21.2).max(8.9) * nh.sqrt()).exp2();
            s.diffuse * (transmitted / 0.96) * (single + retro).min(PI)
        }
        DiffuseModel::Eon => {
            let r = rough * 0.4;
            let rho = s.diffuse * (Vec3::ONE + 0.189468 * (Vec3::ONE - s.diffuse) * r);
            let t = 2. * vh * vh - 1. - nv * nl;
            let a = 1. - r * (1. - 1. / (1.5 - 2. / (3. * PI)));
            let single = a * (1. + r * (t / nv.max(nl).max(1e-6)).max(t));
            let multiple = 1. - a * (1. + r * 0.262048 * (1. - 0.5 * (nl + nv)));
            let layer = eon_factor(nl, s.roughness, rough) * eon_factor(nv, s.roughness, rough);
            transmitted / 0.96 * layer * rho * (Vec3::splat(single) + rho * multiple)
        }
    }
}
