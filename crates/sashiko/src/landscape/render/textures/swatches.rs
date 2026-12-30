//! Small, stable swatches shared by the stream bed and the bridge.
//! All inputs are linear distances on the object, independent of the view.
use super::*;

const PEBBLES: u32 = 512;

pub(super) fn gravel_desc() -> ImageDesc {
    ImageDesc::rgba8_srgb(PEBBLES, PEBBLES).with_mip_levels(5)
}

/// Four rows of material pairs. Select one of sixteen variants per piece,
/// never by camera or frame. UVs run lengthwise down veins and bark.
pub(super) fn litter() -> Vec<u8> {
    let mut texels = Vec::with_capacity((PEBBLES * PEBBLES * 4) as usize);
    for j in 0..PEBBLES {
        for i in 0..PEBBLES {
            let k = (i / 64 + j / 64 * 8) as usize;
            let (x, y) = (i as f32, j as f32);
            let u = (i % 64) as f32 - 31.5;
            let v = (j % 64) as f32 - 31.5;
            let grain = noise(x, y);
            let coarse = noise(x * 0.19, y * 0.16);
            let (tint, gain) = match k / 16 {
                0 => {
                    let hue = [
                        [151, 133, 110],
                        [113, 106, 99],
                        [194, 185, 171],
                        [125, 105, 84],
                        [169, 163, 146],
                        [93, 84, 73],
                        [197, 170, 130],
                        [128, 125, 118],
                    ];
                    let rim = ((u * u + v * v) / 650.).min(1.);
                    (
                        hue[k % 8],
                        (1. - 0.52 * rim) * (1. + 0.28 * grain + 0.22 * coarse),
                    )
                }
                1 => {
                    let hue = [
                        [155, 104, 49],
                        [177, 127, 65],
                        [123, 77, 38],
                        [141, 123, 53],
                        [174, 101, 38],
                        [112, 83, 36],
                        [125, 111, 62],
                        [96, 85, 49],
                    ];
                    let vein = (1. - 0.92 * u.abs()).max(0.)
                        + 0.41
                            * (1. - ((v - u.abs() * 0.71 + 3.8).rem_euclid(7.6) - 3.8).abs())
                                .max(0.);
                    (
                        hue[k % 8],
                        0.97 + 0.40 * vein + 0.12 * grain + 0.21 * coarse - 0.21 * (u / 23.).abs(),
                    )
                }
                2 => {
                    let hue = [[95, 110, 42], [123, 129, 49], [80, 99, 43], [96, 103, 48]];
                    let life = noise(x * 0.42 + coarse, y * 0.4);
                    (
                        hue[k % 4],
                        (1.06 + 0.35 * grain + 0.29 * life + 0.23 * coarse)
                            * (1. - 0.59 * ((u * u + v * v) / 625.).min(1.)),
                    )
                }
                _ => {
                    let hue = [[114, 82, 54], [139, 107, 72], [96, 69, 50], [153, 125, 91]];
                    let fibre = noise(x * 0.55 + coarse, y * 0.05);
                    (
                        hue[k % 4],
                        0.94 + 0.27 * coarse + 0.36 * fibre + 0.18 * grain,
                    )
                }
            };
            texels.extend(tint.map(|c| (c as f32 * gain) as u8));
            texels.push(255);
        }
    }
    mip_chain(gravel_desc(), texels, true)
}

/// All swatches are aligned to a multiple of the coarsest mip footprint.
/// Average squared sRGB samples in approximate linear light, and the
/// signed components of the tangent normals directly in unorm space.
pub(super) fn mip_chain(desc: ImageDesc, mut bytes: Vec<u8>, srgb: bool) -> Vec<u8> {
    let [mut w, mut h] = [desc.width as usize, desc.height as usize];
    bytes.reserve(w * h * 4 / 3);
    for _ in 1..desc.mip_levels {
        let first = bytes.len() - 4 * w * h;
        for y in (0..h).step_by(2) {
            for x in (0..w).step_by(2) {
                for k in 0..3 {
                    let i = first + 4 * (x + y * w) + k;
                    let samples = [i, i + 4, i + 4 * w, i + 4 * w + 4].map(|j| f32::from(bytes[j]));
                    let channel = if srgb {
                        (samples.map(|v| v * v).iter().sum::<f32>() * 0.25).sqrt()
                    } else {
                        samples.iter().sum::<f32>() * 0.25
                    };
                    bytes.push(channel.round() as u8);
                }
                bytes.push(255);
            }
        }
        w /= 2;
        h /= 2;
    }
    bytes
}

pub(super) fn gravel() -> Vec<u8> {
    const PALETTE: [[u8; 3]; 16] = [
        [180, 157, 119],
        [151, 133, 108],
        [193, 156, 106],
        [116, 108, 89],
        [155, 145, 128],
        [130, 119, 87],
        [204, 178, 133],
        [101, 104, 99],
        [170, 145, 101],
        [174, 162, 137],
        [136, 114, 81],
        [165, 152, 125],
        [123, 116, 104],
        [217, 182, 111],
        [114, 97, 75],
        [166, 134, 98],
    ];
    let texel = |i: u32, j: u32| -> [u8; 3] {
        let k = (i / 64 + j / 64 * 8) as usize;
        let (x, z) = (i as f32, j as f32);
        let grain = noise(x, z);
        let body = noise(x * 0.16, z * 0.21);
        let layers = noise(x * 0.09, z * 0.08);
        let veins = (noise(x * 0.094 + z * 0.042, z * 0.052) + 0.15 * body + 0.11 * grain).abs();
        let vein = ((0.076 - veins) * 14.).clamp(0., 1.);
        let u = (i % 64) as f32 - 31.5;
        let v = (j % 64) as f32 - 31.5;
        // Interstitial occlusion without a baked lighting direction.
        let edge = ((u * u + v * v) / 746.).clamp(0., 1.);
        let mineral = 1. + 0.14 * grain + 0.15 * body + 0.10 * layers + 0.24 * vein;
        let tint = PALETTE[k % 16];
        if k >= 32 {
            // The exposed bars include pale quartz, slate and speckled
            // granite. Loose grit darkens the seams around each pebble.
            let hue = match (k * 7 + k / 8) % 9 {
                0 | 1 => [1.04, 1., 0.95],
                2 | 3 => [0.57, 0.72, 0.88],
                _ => [0.82, 0.92, 1.03],
            };
            let gain = (1. - edge * 0.73) * (mineral + 0.14 * grain + 0.09 * layers + 0.13 * vein);
            return std::array::from_fn(|c| (tint[c] as f32 * hue[c] * gain * 0.74) as u8);
        }
        // Water fills pores and reduces the stone/air contrast. A few
        // pale quartz veins remain distinct from the dark river gravel.
        let gain = (1. - edge * 0.58) * mineral;
        let wet = if k % 7 == 1 { 0.73 } else { 0.64 };
        std::array::from_fn(|k| (tint[k] as f32 * gain * wet * [1.06, 1., 0.91][k]) as u8)
    };
    let mut bytes = Vec::with_capacity((PEBBLES * PEBBLES * 4) as usize);
    for y in 0..PEBBLES {
        for x in 0..PEBBLES {
            bytes.extend(texel(x, y));
            bytes.push(255);
        }
    }
    mip_chain(gravel_desc(), bytes, true)
}
