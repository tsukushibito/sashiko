//! Independent filters for the cutout and the material seen through it.
use super::{Image, Maps};
use crate::texture::Filter;
use sashiko_vegetation_cook::tree::pine::game::Atlas;

pub struct Sprays {
    pub maps: Maps,
    detail: Image,
    axes: Image,
}

impl Sprays {
    pub fn new(atlas: Atlas) -> Self {
        let side = atlas.side;
        let color = Image {
            side,
            pixels: atlas.pixels,
        };
        let detail = Image {
            side,
            pixels: atlas.detail,
        };
        let axes = Image {
            side,
            pixels: atlas.axes,
        };
        // Standard glTF needs actual XYZ and non-metallic ORM. Keep the
        // signed axis and transmission in the native payload only.
        let normal = Image::build(side, |x, y| {
            let [r, g, _, _] = detail.at(x, y);
            let [u, v] = [r, g].map(|b| f32::from(b) / 127.5 - 1.);
            let z = (1. - u * u - v * v).max(0.).sqrt();
            [r, g, ((z + 1.) * 127.5).round() as u8, 255]
        });
        let orm = Image::build(side, |x, y| [detail.at(x, y)[2], 173, 0, 255]);
        Self {
            maps: Maps { color, normal, orm },
            detail,
            axes,
        }
    }

    pub fn levels(&self) -> [Vec<u8>; 3] {
        let mut result =
            std::array::from_fn(|_| Vec::with_capacity(self.maps.color.pixels.len() * 6));
        let mut level;
        let mut maps = [&self.maps.color, &self.detail, &self.axes];
        // Carry unmodified opacity as weights. Coverage rescaling for alpha
        // testing must not turn sparse edges into oversized contributions.
        let mut weights = maps[0]
            .pixels
            .iter()
            .map(|p| u32::from(p[3]))
            .collect::<Vec<_>>();
        loop {
            // Adjust only the exported mask. Reusing corrected alpha in
            // the next reduction compounds the bias at each smaller mip.
            for (i, &pixel) in maps[0].pixels.iter().enumerate() {
                // The last two of eight atlas rows belong only to the far LOD.
                let mask = if i >= maps[0].pixels.len() * 3 / 4 {
                    fan_cutout(
                        &self.maps.color,
                        maps[0].side,
                        i,
                        pixel,
                        maps[2].pixels[i][3],
                    )
                } else {
                    cutout(pixel, i, maps[0].side)
                };
                result[0].extend_from_slice(&mask);
            }
            result[1].extend_from_slice(maps[1].pixels.as_flattened());
            result[2].extend_from_slice(maps[2].pixels.as_flattened());
            if maps[0].side == 4 {
                break;
            }
            let [color, detail, axes] = maps;
            let mut next = color.half(Filter::Cutout);
            if next.side >= 8 {
                next.preserve_coverage::<64>(color, 8);
            }
            let d = reduce(detail, &weights, [128, 128, 255, 0]);
            let a = reduce(axes, &weights, [128, 128, 128, 0]);
            for y in 0..next.side {
                for x in 0..next.side {
                    let i = 2 * (y * color.side + x);
                    weights[y * next.side + x] = weights[i]
                        + weights[i + 1]
                        + weights[i + color.side]
                        + weights[i + color.side + 1];
                }
            }
            level = [next, d, a];
            maps = level.each_ref();
        }
        result
    }
}

// A twig uses overlapping cards, while a whole spray loses thin tips
// to bilinear filtering before the alpha test. Fit the transition band
// against the master projections. Keep solid stems and empty sky exact.
fn cutout(mut pixel: [u8; 4], i: usize, side: usize) -> [u8; 4] {
    let gain = if i < side * side / 2 { -0.19 } else { 0.52 };
    let a = f32::from(pixel[3]);
    pixel[3] = (a + gain * a.min(255. - a)).round() as u8;
    pixel
}

// For a distant fan the box average can seal all the sky between
// shoots. Retain a stratified sample from the actual high resolution
// silhouette. Its position is fixed in the atlas, independent of wind,
// camera and draw order. Fade back to area coverage for tiny fans.
fn fan_cutout(source: &Image, side: usize, i: usize, mut pixel: [u8; 4], needle: u8) -> [u8; 4] {
    let stride = source.side / side;
    if stride == 1 {
        return pixel;
    }
    // Keep twig links continuous. The third map holds the fraction of
    // foliage among opaque samples, excluding the empty background.
    let area = pixel[3] as f32;
    let area = area + 0.18 * area.min(255. - area);
    if side < 64 {
        pixel[3] = area.round() as u8;
        return pixel;
    }
    if needle < 96 && pixel[3] >= 18 {
        pixel[3] = pixel[3].max(118);
        return pixel;
    }
    let x = i % side;
    let y = i / side;
    // Odd determinant makes this a permutation for power-of-two strides:
    // visit every subpixel phase once in each stride-by-stride block.
    let a = (x * 13 + y * 7) % stride;
    let b = (x * 5 + y * 8) % stride;
    let sample = source.at(x * stride + a, y * stride + b);
    let w = if side == 64 { 0.4 } else { 0.85 } * (needle as f32 / 255.);
    // Carry some of the same visible needle's pigment to keep small
    // clusters distinct. Empty source samples contribute no tint.
    let tint = w * 0.65 * (sample[3] as f32 / 255.);
    for (c, src) in pixel[..3].iter_mut().zip(sample) {
        *c = (*c as f32 * (1. - tint) + src as f32 * tint).round() as u8;
    }
    pixel[3] = (area * (1. - w) + sample[3] as f32 * w).round() as u8;
    pixel
}

fn reduce(image: &Image, weights: &[u32], empty: [u8; 4]) -> Image {
    Image::build(image.side / 2, |x, y| {
        let i = 2 * (y * image.side + x);
        let mut sum = [0_u32; 4];
        let mut total = 0;
        for j in [i, i + 1, i + image.side, i + image.side + 1] {
            total += weights[j];
            for (channel, b) in sum.iter_mut().zip(image.pixels[j]) {
                *channel += weights[j] * u32::from(b);
            }
        }
        // Do not normalize the filtered vector. Its length carries angular
        // coherence into lighting and suppresses glints on distant branches.
        if total == 0 {
            empty
        } else {
            sum.map(|v| ((v + total / 2) / total) as u8)
        }
    })
}

#[cfg(test)]
mod tests;
