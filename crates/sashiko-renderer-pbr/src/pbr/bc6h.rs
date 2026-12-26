//! One-subset BC6H_UF16 mode 11, with two independent RGB10 endpoints and
//! four-bit interpolation indices. All other BC6H modes are excluded by the
//! compact asset versions so the portable fallback decodes exactly this mode.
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

fn linear(rgb: [u16; 3]) -> [f32; 3] {
    rgb.map(|h| f16::from_bits(h).to_f32())
}

struct Fit {
    a: [u16; 3],
    b: [u16; 3],
    indices: [u8; 16],
    error: f32,
}

impl Fit {
    fn evaluate(a: [u16; 3], b: [u16; 3], samples: &[[f32; 3]; 16]) -> Self {
        let colors = palette(a, b).map(linear);
        let mut error = 0.;
        let indices = samples.map(|rgb| {
            let mut best = (0, f32::INFINITY);
            for (i, color) in colors.iter().enumerate() {
                let delta: f32 = (0..3).map(|c| (rgb[c] - color[c]).powi(2)).sum();
                if delta < best.1 {
                    best = (i as u8, delta);
                }
            }
            let level = rgb.into_iter().fold(0.0_f32, f32::max);
            // Compare errors at both ends of the block's dynamic range. Keep
            // black shadows and padding within the bounded near-black level.
            if level == 0. && best.1 > 3.1e-8 {
                error = f32::INFINITY;
            } else {
                error += best.1 / (level + 0.001);
            }
            best.0
        });
        Self {
            a,
            b,
            indices,
            error,
        }
    }

    // Refit both endpoints for the chosen interpolation indices. The half-value
    // spacing doubles per exponent, so weight each channel's residual by the
    // square of its spacing when solving in hardware interpolation coordinates.
    fn refine(&self, half: &[[u16; 3]; 16], samples: &[[f32; 3]; 16]) -> Self {
        let mut a = self.a;
        let mut b = self.b;
        for c in 0..3 {
            let (mut aa, mut ab, mut bb, mut ay, mut by) = (0., 0., 0., 0., 0.);
            for (i, &index) in self.indices.iter().enumerate() {
                let t = WEIGHTS[index as usize] as f32 / 64.;
                let y = f32::from(half[i][c]);
                let level = samples[i].into_iter().fold(0.0_f32, f32::max);
                let w = samples[i][c].max(0.00001).powi(2) / (level + 0.001);
                aa += w * (1. - t) * (1. - t);
                ab += w * (1. - t) * t;
                bb += w * t * t;
                ay += w * (1. - t) * y;
                by += w * t * y;
            }
            let det = aa * bb - ab * ab;
            if det > aa * bb * 0.00001 {
                a[c] = quantize(((ay * bb - by * ab) / det).round().clamp(0., 31743.) as u16);
                b[c] = quantize(((by * aa - ay * ab) / det).round().clamp(0., 31743.) as u16);
            }
        }
        if half.contains(&[0; 3]) {
            let limit = quantize(f16::from_f32(0.0001).to_bits());
            a = a.map(|q| q.min(limit));
        }
        Self::evaluate(a, b, samples)
    }
}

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
        let values = samples.map(linear);
        let range: [f32; 3] = std::array::from_fn(|c| linear(hi)[c] - linear(lo)[c]);
        let axis = (0..3)
            .max_by(|&i, &j| range[i].total_cmp(&range[j]))
            .unwrap();
        let low = if samples.contains(&[0; 3]) {
            [0; 3]
        } else {
            *samples.iter().min_by_key(|s| s[axis]).unwrap()
        };
        let high = *samples.iter().max_by_key(|s| s[axis]).unwrap();
        let mut best = Fit::evaluate(low.map(quantize), high.map(quantize), &values);
        // Padding adjacent to a bright chart can cover most of a block's log
        // range. A bounded near-black endpoint gives the chart more precision.
        let near_black: [u16; 3] = std::array::from_fn(|c| {
            low[c].max(f16::from_f32((linear(high)[c] / 512.).min(0.0001)).to_bits())
        });
        if near_black != low {
            let trial = Fit::evaluate(near_black.map(quantize), best.b, &values);
            if trial.error < best.error {
                best = trial;
            }
        }
        for _ in 0..2 {
            let improved = best.refine(samples, &values);
            if improved.error >= best.error {
                break;
            }
            best = improved;
        }
        a = best.a;
        b = best.b;
        indices = best.indices;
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
