//! Sixteen strips share blade-local u across the leaf and v from sheath to tip.
use super::Plant;
pub fn texel(p: &Plant, tile: usize, u: f32, v: f32, source: [u8; 4]) -> [[u8; 4]; 3] {
    let slot = tile % 8;
    let dry = slot >= 5;
    let silk = slot == 7;
    let x = (2. * u - 1.).clamp(-1., 1.);
    let [r, g, b, _] = source.map(f32::from);
    let stain = ((r - g + 12.) / 53.).clamp(0., 1.);
    let fibre = ((g - 116.) / 124.).clamp(-0.6, 0.55);
    let stripe = (x * 42. + fibre * 0.42).sin() * p.veins;
    let rib = (1. - x.abs() * 10.).max(0.) * p.veins * if tile >= 8 { 1. } else { 0.3 };
    let shade = (0.54 + 0.46 * (v * 2.6).min(1.))
        * (1. + 0.28 * fibre + stripe * 0.024 + x.abs().powi(12) * 0.07);
    let green = if tile >= 8 {
        [125., 96., 72., 82., 119., 154., 182., 228.]
    } else {
        [134., 107., 86., 92., 130., 148., 181., 209.]
    };
    let raw = green[slot];
    let tone = if dry {
        [raw + 22., raw, raw * 0.66]
    } else {
        [raw * 0.735, raw, raw * 0.391 + 0.06 * b]
    };
    let wear =
        (v * 16. - 15.95 + p.injury * (slot as f32 + 0.4) * 0.87 + stain * 0.52).clamp(0., 1.);
    let mut color = [255; 4];
    for c in 0..3 {
        let faded = tone[c] * (1. - wear) + [188., 151., 82.][c] * wear;
        color[c] = ((faded * (1. - 0.25 * stain) + rib * 51.) * shade * p.pigment) as u8;
    }
    if silk {
        let strands = ((x * 15. + v * 1.4 + fibre * 0.63).cos() + 1.) * 0.5;
        color = [
            235,
            228,
            202,
            ((1. - x * x) * (1. - v * v) * (0.12 + strands) * 362.) as u8,
        ];
    }
    let ao = (0.53 + 0.47 * (v * 2.8).min(1.)) * 255.;
    let t = p.transmission
        * (1. - 0.52 * rib)
        * (1. - 0.5 * wear)
        * if silk {
            1.2
        } else if dry {
            0.27
        } else {
            1.
        };
    let detail = [
        (128. + stripe * 12. + rib * x.signum() * 37. + fibre * 9.) as u8,
        (128. + fibre * 5.) as u8,
        ao as u8,
        (255. * t) as u8,
    ];
    let rough = p.roughness + 0.09 * fibre + if dry { 0.17 } else { 0. };
    [
        color,
        detail,
        [
            ao as u8,
            (255. * rough) as u8,
            (244. - stain * 57.) as u8,
            255,
        ],
    ]
}
