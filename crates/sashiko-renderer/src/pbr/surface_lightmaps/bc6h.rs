//! One-subset BC6H_UF16 mode 11, with two independent RGB10 endpoints and
//! four-bit interpolation indices. All other BC6H modes are excluded by the
//! surface asset version so the portable fallback decodes exactly this mode.
use half::f16;

const WEIGHTS: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

fn unquantize(q: u16) -> i32 {
    match q {
        0 => 0,
        1023 => 65535,
        _ => i32::from(q) * 64 + 32,
    }
}

fn quantize(bits: u16) -> u16 {
    // Adjacent interior endpoints decode 31 half bit-pattern units apart.
    let q = bits / 31;
    [q.saturating_sub(1), q.min(1023), (q + 1).min(1023)]
        .into_iter()
        .min_by_key(|&q| (unquantize(q) * 31 / 64 - i32::from(bits)).abs())
        .unwrap()
}

fn palette(a: [u16; 3], b: [u16; 3]) -> [[u16; 3]; 16] {
    let a = a.map(unquantize);
    let b = b.map(unquantize);
    WEIGHTS.map(|weight| {
        std::array::from_fn(|c| {
            let v = (a[c] * (64 - weight) + b[c] * weight + 32) >> 6;
            ((v * 31) >> 6) as u16
        })
    })
}

/// Fit a line in unsigned-half bit-pattern space, where hardware interpolates.
/// Choosing actual texel colors as endpoints preserves correlated HDR channels.
pub(super) fn encode(samples: &[[u16; 3]; 16]) -> [u8; 16] {
    let mut lo = samples[0];
    let mut hi = samples[0];
    for rgb in &samples[1..] {
        for c in 0..3 {
            lo[c] = lo[c].min(rgb[c]);
            hi[c] = hi[c].max(rgb[c]);
        }
    }
    let mut indices = [0u8; 16];
    let (mut a, mut b) = (lo.map(quantize), hi.map(quantize));
    if lo != hi {
        let axis = (0..3).max_by_key(|&c| hi[c] - lo[c]).unwrap();
        a = samples
            .iter()
            .min_by_key(|s| s[axis])
            .unwrap()
            .map(quantize);
        b = samples
            .iter()
            .max_by_key(|s| s[axis])
            .unwrap()
            .map(quantize);
        let colors = palette(a, b);
        for (index, rgb) in indices.iter_mut().zip(samples) {
            *index = colors
                .iter()
                .enumerate()
                .min_by_key(|(_, color)| {
                    (0..3)
                        .map(|c| {
                            let delta = i32::from(color[c]) - i32::from(rgb[c]);
                            (delta * delta) as u32
                        })
                        .sum::<u32>()
                })
                .unwrap()
                .0 as u8;
        }
    }
    // The first index has an implicit zero MSB. Reversing endpoints and
    // complementing every index describes the identical interpolated colors.
    if indices[0] >= 8 {
        std::mem::swap(&mut a, &mut b);
        indices = indices.map(|i| 15 - i);
    }
    let mut block = 3u128;
    let mut shift = 5;
    for q in a.into_iter().chain(b) {
        block |= u128::from(q) << shift;
        shift += 10;
    }
    for (i, index) in indices.into_iter().enumerate() {
        block |= u128::from(index) << shift;
        shift += if i == 0 { 3 } else { 4 };
    }
    block.to_le_bytes()
}

pub(super) fn decode(block: [u8; 16]) -> [[f32; 3]; 16] {
    let mut bits = u128::from_le_bytes(block) >> 5;
    let mut endpoint = || {
        std::array::from_fn(|_| {
            let q = bits as u16 & 1023;
            bits >>= 10;
            q
        })
    };
    let colors = palette(endpoint(), endpoint());
    std::array::from_fn(|i| {
        let width = if i == 0 { 3 } else { 4 };
        let index = (bits as usize) & ((1 << width) - 1);
        bits >>= width;
        colors[index].map(|h| f16::from_bits(h).to_f32())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_and_anchor_follow_the_hardware_bit_layout() {
        // Endpoints (0,0,0) and (1023,1023,1023), indices 0 then 15.
        let block = 3u128 | (((1u128 << 30) - 1) << 35) | (u128::MAX << 68);
        let decoded = decode(block.to_le_bytes());
        assert_eq!(decoded[0], [0.; 3]);
        assert!(decoded[1..].iter().all(|p| *p == [65504.; 3]));
        let samples = std::array::from_fn(|i| [if i == 0 { 0x7bff } else { 0 }; 3]);
        let encoded = encode(&samples);
        assert_eq!(encoded[0] & 31, 3);
        let colors = decode(encoded);
        assert_eq!(colors[0], [65504.; 3]);
        assert_eq!(colors[15], [0.; 3]);
    }
}
