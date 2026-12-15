//! CPU box filters shared by offline asset cookers. Alpha is always linear.
//! Coverage correction belongs to the caller, which knows the mask layout.
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// Average sRGB colors in linear light.
    Color,
    /// Weight linear-light colors by alpha. Preserve straight alpha on output.
    Cutout,
    /// Average independent linear channels (e.g. ORM).
    Linear,
    /// Decode and renormalize tangent-space normal vectors.
    Normal,
}

// Each destination texel covers a box in the source. Integer overlap lengths
// include fractional border texels for odd dimensions and keep axes independent.
fn footprint(index: usize, src: usize, dst: usize) -> Range<u64> {
    let first = index as u64 * src as u64;
    first / dst as u64..(first + src as u64).div_ceil(dst as u64)
}

fn overlap(sample: u64, index: usize, src: usize, dst: usize) -> f64 {
    let dst = dst as u64;
    let first = index as u64 * src as u64;
    ((first + src as u64).min((sample + 1) * dst) - first.max(sample * dst)) as f64
}

pub fn srgb_to_linear(value: f64) -> f64 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(value: f64) -> f64 {
    if value <= 0.0031308 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

/// Halve both dimensions, rounding down to at least one texel.
///
/// # Panics
/// The decoded level must be nonempty, with exactly width × height RGBA
/// texels and dimensions representable as u32.
pub fn downsample(pixels: &[[u8; 4]], width: usize, height: usize, filter: Filter) -> Vec<[u8; 4]> {
    assert!(!pixels.is_empty() && width <= u32::MAX as usize && height <= u32::MAX as usize);
    assert_eq!(width.checked_mul(height), Some(pixels.len()));
    let w = (width / 2).max(1);
    let h = (height / 2).max(1);
    let mut out = Vec::with_capacity(w * h);
    let to_linear: [f64; 256] = std::array::from_fn(|i| {
        let value = i as f64 / 255.;
        match filter {
            Filter::Color | Filter::Cutout => srgb_to_linear(value),
            Filter::Normal => 2. * value - 1.,
            Filter::Linear => value,
        }
    });
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.; 4];
            for sy in footprint(y, height, h) {
                let wy = overlap(sy, y, height, h);
                for sx in footprint(x, width, w) {
                    let weight = wy * overlap(sx, x, width, w);
                    let pixel = pixels[sy as usize * width + sx as usize];
                    // Keep alpha in byte units. Normalizing and rescaling a
                    // half-way value can move it below the rounding boundary.
                    let alpha = f64::from(pixel[3]);
                    let rgb_weight = if filter == Filter::Cutout {
                        weight * alpha
                    } else {
                        weight
                    };
                    for channel in 0..3 {
                        sum[channel] += rgb_weight * to_linear[pixel[channel] as usize];
                    }
                    sum[3] += weight * alpha;
                }
            }
            let [r, g, b, alpha] = sum.map(|v| v / (width as f64 * height as f64));
            let rgb = match filter {
                Filter::Cutout if alpha > 0. => [r, g, b].map(|v| linear_to_srgb(v / alpha)),
                Filter::Color | Filter::Cutout => [r, g, b].map(linear_to_srgb),
                Filter::Linear => [r, g, b],
                Filter::Normal => {
                    let length = (r * r + g * g + b * b).sqrt();
                    if length > 1e-12 {
                        [r, g, b].map(|v| 0.5 + 0.5 * v / length)
                    } else {
                        [0.5, 0.5, 1.]
                    }
                }
            };
            let [r, g, b] = rgb.map(|v| (v * 255.).round() as u8);
            out.push([r, g, b, alpha.round() as u8]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_rounds_half_up_even_for_unequal_samples() {
        let pixels = [1, 65, 0, 0].map(|a| [213, 97, 5, a]);
        assert_eq!(
            downsample(&pixels, 2, 2, Filter::Cutout),
            [[213, 97, 5, 17]]
        );
    }

    #[test]
    fn only_cutouts_weight_linear_light_by_coverage() {
        let pixels = [[255, 0, 0, 0], [0, 255, 0, 255]];
        assert_eq!(
            downsample(&pixels, 2, 1, Filter::Cutout),
            [[0, 255, 0, 128]]
        );
        assert_eq!(
            downsample(&pixels, 2, 1, Filter::Color),
            [[188, 188, 0, 128]]
        );
        assert_eq!(
            downsample(&pixels, 2, 1, Filter::Linear),
            [[128, 128, 0, 128]]
        );
    }

    #[test]
    fn diagonal_normal_is_renormalized_after_filtering() {
        let pixels = [[255, 128, 128, 255], [128, 255, 128, 255]];
        assert_eq!(
            downsample(&pixels, 2, 1, Filter::Normal),
            [[218, 218, 128, 255]]
        );
    }

    #[test]
    fn odd_width_covers_both_edges_and_splits_the_middle_texel() {
        let pixels = [0, 0, 100, 0, 200].map(|v| [v; 4]);
        assert_eq!(
            downsample(&pixels, 5, 1, Filter::Linear),
            [[20; 4], [100; 4]]
        );
    }
}
