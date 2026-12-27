//! The outer slopes have no tree instances. Vary the forest colour at
//! stand, canopy and branch scales. Direct light comes from the sky model.
use super::ImageDesc;

const SIDE: u32 = 512;

pub(super) fn desc() -> ImageDesc {
    ImageDesc::rgba8_srgb(SIDE, SIDE).with_mip_levels(SIDE.ilog2() + 1)
}

fn value(x: u32, y: u32, scale: u32) -> f32 {
    let n = SIDE / scale;
    let at = |a: u32, b: u32| {
        let z = (a % n).wrapping_mul(0x91e1_0da5) ^ (b % n).wrapping_mul(0xbc6f_13d5) ^ scale;
        let z = (z ^ (z >> 16)).wrapping_mul(0x7feb_352d);
        ((z ^ (z >> 15)).wrapping_mul(0x846c_a68b) >> 8) as f32 / 8_388_608. - 1.
    };
    let (u, v) = (x / scale, y / scale);
    let mix = |a, b, d| a + (b - a) * (d % scale) as f32 / scale as f32;
    mix(
        mix(at(u, v), at(u + 1, v), x),
        mix(at(u, v + 1), at(u + 1, v + 1), x),
        y,
    )
}

/// Approximate linear-space filtering in the dark range of the canopy.
/// The chain is prepared once, even if the viewer crosses many sectors.
pub(super) fn cover(tint: [u8; 3]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((SIDE * SIDE * 4 * 4 / 3) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let grove = value(x, y, 32);
            let tree = value(x, y, 4);
            let gain = (1. + 0.44 * grove + 0.57 * tree + 0.45 * value(x, y, 1)).max(0.23);
            bytes.extend(tint.map(|v| (f32::from(v) * gain).round() as u8));
            bytes.push(255);
        }
    }
    let mut side = SIDE as usize;
    while side > 1 {
        let start = bytes.len() - side * side * 4;
        for z in (0..side).step_by(2) {
            for x in (0..side).step_by(2) {
                for k in 0..3 {
                    let a = start + (z * side + x) * 4 + k;
                    let sum = [a, a + 4, a + 4 * side, a + 4 * side + 4]
                        .map(|i| f32::from(bytes[i]).powi(2))
                        .iter()
                        .sum::<f32>();
                    bytes.push((sum * 0.25).sqrt().round() as u8);
                }
                bytes.push(255);
            }
        }
        side /= 2;
    }
    bytes
}
