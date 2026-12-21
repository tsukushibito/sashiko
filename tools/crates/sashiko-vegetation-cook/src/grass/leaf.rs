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
    let shade = (0.49 + 0.51 * (v * 1.85).min(1.))
        * (1. + 0.36 * fibre + stripe * 0.038 + x.abs().powi(12) * 0.07);
    let green = if tile >= 8 {
        [125., 96., 72., 82., 119., 154., 182., 228.]
    } else {
        [134., 107., 86., 92., 130., 148., 181., 209.]
    };
    let raw = green[slot];
    let tone = if dry {
        [raw + 22., raw, raw * 0.66]
    } else {
        [raw * (0.72 + 0.12 * stain), raw, raw * 0.433 + 0.085 * b]
    };
    let wear =
        (v * 16. - 15.95 + p.injury * (slot as f32 + 0.4) * 0.87 + stain * 0.52).clamp(0., 1.);
    // The pale basal fibres gradually pick up chlorophyll. The upright
    // sheath samples only the base of the youngest leaf (slot zero).
    let green_at = (v / 0.10).min(1.);
    let pigment = if dry {
        1.
    } else {
        green_at * green_at * (3. - 2. * green_at)
    };
    let mut color = [255; 4];
    for c in 0..3 {
        let living = [152., 150., 93.][c] * (1. - pigment) + tone[c] * pigment;
        let faded = living * (1. - wear) + [188., 151., 82.][c] * wear;
        color[c] = ((faded * (1. - 0.25 * stain) + rib * 51.) * shade * p.pigment) as u8;
    }
    if silk {
        let strands = ((x * 12. + v * 3.4 + fibre * 0.43).cos() + 1.) * 0.5;
        let cream = (192. + v * 52. + fibre * 16.) as u8;
        color = [
            cream,
            cream.saturating_sub(5),
            cream.saturating_sub(19),
            ((1. - x * x) * (1. - v * v) * (0.24 + strands) * 445.) as u8,
        ];
    }
    let ao = if silk {
        240.
    } else {
        (0.42 + 0.58 * (v * 2.1).min(1.)) * 255.
    };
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
