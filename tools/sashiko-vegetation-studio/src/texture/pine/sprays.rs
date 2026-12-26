//! Independent filters for the cutout and the material seen through it.
use super::{Image, Maps};
use crate::texture::{Filter, TWIG_ALPHA};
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
        // Carry fine-level opacity as weights so per-mip hard-cutout
        // rescaling never affects direction or material filtering.
        let mut weights = maps[0]
            .pixels
            .iter()
            .map(|p| u32::from(p[3]))
            .collect::<Vec<_>>();
        let far = weights.len() * 3 / 4;
        calibrate_fans(&mut weights[far..]);
        loop {
            // The shader samples rows 6..8 as probabilities.
            let far = maps[0].pixels.len() * 3 / 4;
            for (i, &pixel) in maps[0].pixels[..far].iter().enumerate() {
                result[0].extend_from_slice(&cutout(pixel, i, maps[0].side));
            }
            if maps[0].side == self.maps.color.side {
                for (&[r, g, b, _], &alpha) in maps[0].pixels[far..].iter().zip(&weights[far..]) {
                    result[0].extend_from_slice(&[r, g, b, alpha as u8]);
                }
            } else {
                result[0].extend_from_slice(maps[0].pixels[far..].as_flattened());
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
            // Filter RGB at the next level with the same area weights.
            let area = (self.maps.color.side / next.side).pow(2) as u32;
            let far = next.pixels.len() * 3 / 4;
            for (pixel, &sum) in next.pixels[far..].iter_mut().zip(&weights[far..]) {
                pixel[3] = ((sum + area / 2) / area) as u8;
            }
            level = [next, d, a];
            maps = level.each_ref();
        }
        result
    }
}

// Match the projected area of the finest authored cutout once, before
// filtering. A gain in [0, 1] keeps p + gain*p*(1-p) monotonic, preserves
// both endpoints, and never thins an already sparse fan.
fn calibrate_fans(weights: &mut [u32]) {
    let mut deficit = 0_i64;
    let mut edges = 0_u64;
    for &a in weights.iter() {
        deficit += 255 * i64::from(a >= u32::from(TWIG_ALPHA)) - i64::from(a);
        edges += u64::from(a * (255 - a));
    }
    if deficit <= 0 || edges == 0 {
        return;
    }
    let gain = (deficit as f64 / edges as f64).min(1. / 255.);
    for a in weights {
        *a += (gain * f64::from(*a * (255 - *a))).round() as u32;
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
