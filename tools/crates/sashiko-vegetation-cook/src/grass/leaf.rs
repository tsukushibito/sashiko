//! Sixteen strips share blade-local u across the leaf and v from sheath to tip.
use super::{Plant, Season, growth::susuki::RACEME_TILE};
pub fn texel(p: &Plant, tile: usize, u: f32, v: f32, source: [u8; 4]) -> [[u8; 4]; 3] {
    let slot = tile % 8;
    let dry = slot >= 5;
    let spikelets = tile == usize::from(RACEME_TILE) && p.susuki.is_some();
    let silk = slot == 7 || spikelets;
    let x = (2. * u - 1.).clamp(-1., 1.);
    let [r, g, b, _] = source.map(f32::from);
    let stain = ((r - g + 12.) / 53.).clamp(0., 1.);
    let fibre = ((g - 116.) / 124.).clamp(-0.6, 0.55);
    let stripe = (x * 42. + fibre * 0.42).sin() * p.veins;
    let rib = (1. - x.abs() * 10.).max(0.) * p.veins * if tile >= 8 { 1. } else { 0.3 };
    let shade = (0.49 + 0.51 * (v * 1.85).min(1.))
        * (1. + 0.36 * fibre + stripe * 0.038 + x.abs().powi(12) * 0.07);
    let green = if p.susuki.is_some() {
        [149., 116., 102., 95., 128., 148., 177., 231.]
    } else if tile >= 8 {
        [125., 96., 72., 82., 119., 154., 182., 228.]
    } else {
        [134., 107., 86., 92., 130., 148., 181., 209.]
    };
    let raw = green[slot];
    let mut tone = if dry {
        [raw + 22., raw, raw * 0.66]
    } else {
        [raw * (0.72 + 0.12 * stain), raw, raw * 0.433 + 0.085 * b]
    };
    if !dry && p.fresh > 0. {
        // New growth is both lighter and more yellow. It emerges
        // through a darker nest of the preceding season's leaves.
        let flush = p.fresh * [1., 0.93, 0.77, 0.88, 0.61][slot];
        let pale = [raw * 0.91 + 17., raw + 22., raw * 0.35];
        for (value, target) in tone.iter_mut().zip(pale) {
            *value += flush * (target - *value);
        }
    }
    if p.susuki == Some(Season::Autumn) && !dry {
        // The older leaves and their tips lose chlorophyll first.
        let straw = [0.21, 0.38, 0.49, 0.56, 0.71][slot] + v * 0.18 + stain * 0.09;
        for (value, gold) in tone.iter_mut().zip([189., 153., 76.]) {
            *value += (gold - *value) * straw;
        }
    }
    let midrib = if p.susuki.is_some() && !dry {
        114.
    } else {
        51.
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
        color[c] = ((faded * (1. - 0.25 * stain) + rib * midrib) * shade * p.pigment) as u8;
    }
    if spikelets {
        color = raceme(x, v, fibre, p.silk);
    } else if silk && p.loft > 0. && p.susuki.is_none() {
        // A warm rachis under fine silvery hairs. Limit the width
        // near the joint as well as at the tip. The geometry already
        // tapers, so the outer third only needs a small correction.
        let hair = ((x * (23. + 19. * v) - v * 5.5 + fibre * 3.1).cos() + 1.) * 0.5;
        let width = (0.32 + 0.76 * (v * 3.1).min(1.).sqrt()) * (1. - 0.52 * v.powi(8));
        let radius = x.abs() / width;
        let spine = (1. - radius * 2.9).clamp(0., 1.);
        let shine = (0.76 + 0.25 * (v * 2.6).min(1.)) * (0.90 + 0.14 * hair + fibre * 0.10);
        let opacity = ((1. - radius) * 3.3).clamp(0., 1.) * (0.31 + 0.72 * hair) + spine * 0.62;
        color = [
            (shine * 243. - spine * 23.) as u8,
            (shine * 241. - spine * 31.) as u8,
            (shine * 229. - spine * 44.) as u8,
            (opacity * 255.) as u8,
        ];
    } else if silk {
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

// Pairs of spikelets at roughly 5 mm intervals along a 25 cm branch.
// The two sides have different stalk lengths. Open clusters of basal hairs
// form the silver edge, while the narrow straw axis remains continuous.
fn raceme(x: f32, v: f32, fibre: f32, silk: f32) -> [u8; 4] {
    let radius = x.abs();
    let side = if x < 0. { 0. } else { 0.46 };
    let node = v * 49. + side - radius * 1.3 + 0.1 * fibre;
    let grain = (1. - (node.fract().abs() - 0.5).abs() * 6.).max(0.) * (1. - radius * 1.5).max(0.);
    let hairs = ((node * 19. + radius * 4. + fibre * 1.5).sin() * 0.5 + 0.5)
        * (0.7 + 0.3 * (node * std::f32::consts::TAU).cos());
    let start = (v * 12.).min(1.);
    let fine =
        (0.5 + hairs * 0.5 + fibre * 0.13) * (1. - radius * 0.73) * (0.31 + 1.02 * silk) * start;
    let core = (1. - radius * 5.).max(0.);
    let alpha = (2.4 * core).max(grain * 2.2 * start).max(fine);
    let gold = (grain + core * 0.36 + (1. - start) * 0.42).min(1.);
    let light = 207. + 24. * fibre + 19. * hairs;
    [
        (light - 39. * gold) as u8,
        (light - 8. - 77. * gold) as u8,
        (light - 21. - 115. * gold) as u8,
        (alpha * 255.) as u8,
    ]
}
