//! Calibrate each flat card at export time. Only the cutout changes.
//! Colour, lighting and subsequent levels retain the measured area weights.
use super::{Atlas, Image};
use crate::texture::TWIG_CUTOFF;

const GRID: usize = Atlas::COLUMNS;
const FIRST: usize = Atlas::FOLDED_TILES;
const COUNT: usize = Atlas::FLAT_TILES;
const FAR: usize = COUNT / 2;

pub(super) struct Masks<'a> {
    side: usize,
    strands: &'a [u8],
    wanted: [f32; COUNT],
}

impl<'a> Masks<'a> {
    pub fn new(image: &Image, strands: &'a [u8]) -> Self {
        let n = image.side / GRID;
        let wanted = std::array::from_fn(|index| {
            // A lone plane loses area at oblique angles. Calibrate on the
            // master projections while individual tips are still distinct.
            // Saturation keeps solid wood and empty sky at their endpoints.
            let gain = if index < FAR { 3.5 } else { 3.95 };
            let tile = FIRST + index;
            let mut sum = 0.;
            for y in 0..n {
                for x in 0..n {
                    let a = image.at(tile % GRID * n + x, tile / GRID * n + y)[3];
                    sum += (gain * f32::from(a) / 255.).min(1.);
                }
            }
            sum / (n * n) as f32
        });
        Self {
            side: image.side,
            strands,
            wanted,
        }
    }

    // Keep the same individual needles across mip transitions. Move most
    // of the needle contribution onto the guide as detail becomes subpixel.
    // The woody fraction does not participate in the redistribution.
    fn strand(&self, x: usize, y: usize, scale: usize) -> f32 {
        let mut sum = 0u32;
        for j in y * scale..(y + 1) * scale {
            let start = j * self.side + x * scale;
            sum += self.strands[start..start + scale]
                .iter()
                .map(|&v| u32::from(v))
                .sum::<u32>();
        }
        (sum * Atlas::STRAND_STEP as u32) as f32 / (scale * scale) as f32
    }

    pub fn fit(&self, image: &Image, axes: &Image, rgba: &mut [u8]) {
        let n = image.side / GRID;
        if n < 2 {
            self.tail(image.side, rgba);
            return;
        }
        let scale = self.side / image.side;
        let mut raw = vec![0.; n * n];
        let mut alpha = vec![0; n * n];
        let mut decoded = vec![0; n * n];
        for (index, &wanted) in self.wanted.iter().enumerate() {
            let tile = FIRST + index;
            let x = tile % GRID * n;
            let y = tile / GRID * n;
            // A fan combines several sprays. Increase signed contrast along
            // their strands as the mip loses detail, preserving slits within
            // the fan before fitting the total area. Twigs need less emphasis.
            let reduction = (scale as f32 / 8.).min(1.);
            let amount = if index < FAR {
                0.9 * reduction
            } else {
                0.9 * (scale as f32 / 4.).min(1.) * (1. + 5. * reduction)
            };
            for (i, p) in raw.iter_mut().enumerate() {
                let (u, v) = (x + i % n, y + i / n);
                let a = f32::from(image.at(u, v)[3]);
                let fraction = f32::from(axes.at(u, v)[3]) / 255.;
                let delta = self.strand(u, v, scale) - a * fraction;
                *p = (ridge(image, axes, u, v) + amount * delta).clamp(0., 255.);
            }
            tune(&raw, wanted, &mut alpha, |values| {
                // Two-texel tiles share end points with three neighbours.
                if n == 2 {
                    return filtered_area(values, n);
                }
                decode(values, n, &mut decoded);
                filtered_area(&decoded, n)
            });
            for (i, &a) in alpha.iter().enumerate() {
                rgba[4 * ((y + i / n) * image.side + x + i % n) + 3] = a;
            }
        }
    }

    // Each tile now covers at most one texel. Fit the average of all
    // representatives of a LOD together so the entire crown cannot vanish
    // just because every individual mean falls below the material cutoff.
    fn tail(&self, side: usize, rgba: &mut [u8]) {
        let mut level: Vec<_> = rgba.as_chunks::<4>().0.iter().map(|v| v[3]).collect();
        let mut decoded = vec![0; level.len()];
        let count = side * side / 4;
        for (i, group) in self.wanted.as_chunks::<FAR>().0.iter().enumerate() {
            let band = (2 + i) * count..(3 + i) * count;
            let wanted = group.iter().sum::<f32>() / group.len() as f32;
            let raw: Vec<_> = level[band.clone()].iter().copied().map(f32::from).collect();
            let mut alpha = vec![0; count];
            tune(&raw, wanted, &mut alpha, |values| {
                level[band.clone()].copy_from_slice(values);
                decode(&level, side, &mut decoded);
                filtered_area(&decoded[band.clone()], side)
            });
            level[band.clone()].copy_from_slice(&alpha);
            for (j, &a) in band.zip(&alpha) {
                rgba[4 * j + 3] = a;
            }
        }
    }
}

// Compression creates plateaus. Keep the closest measured gain, including
// the original one when it already fits. Only the working mask is changed.
fn tune(raw: &[f32], wanted: f32, alpha: &mut [u8], mut measure: impl FnMut(&[u8]) -> f32) {
    let apply = |out: &mut [u8], gain: f32| {
        for (p, &a) in out.iter_mut().zip(raw) {
            *p = if a == 255. {
                255
            } else {
                (gain * a).round() as u8
            };
        }
    };
    let (mut low, mut high) = (0.6, 5.);
    let mut best = f32::INFINITY;
    let mut gain = 1.;
    let mut chosen = 1.;
    for _ in 0..9 {
        apply(alpha, gain);
        let actual = measure(alpha);
        let error = (wanted - actual).abs();
        if error < best {
            best = error;
            chosen = gain;
        }
        if error < 0.001 {
            break;
        }
        if actual < wanted {
            low = gain;
        } else {
            high = gain;
        }
        gain = (low + high) * 0.5;
    }
    apply(alpha, chosen);
}

// Sharpen across a coherent needle, not along it. A crossed cluster's
// filtered direction has small magnitude, so the extra contrast fades out.
fn ridge(image: &Image, axes: &Image, x: usize, y: usize) -> f32 {
    let a = f32::from(image.at(x, y)[3]);
    let n = image.side / GRID;
    if a == 0.
        || a == 255.
        || x.is_multiple_of(n)
        || y.is_multiple_of(n)
        || x % n == n - 1
        || y % n == n - 1
    {
        return a;
    }
    let [r, g, _, needles] = axes.at(x, y);
    let [u, v] = [r, g].map(|c| f32::from(c) / 127.5 - 1.);
    let cross = |i, j| {
        a - 0.5 * (f32::from(image.at(i, j)[3]) + f32::from(image.at(2 * x - i, 2 * y - j)[3]))
    };
    let dx = cross(x + 1, y);
    let dy = cross(x, y + 1);
    let diag = cross(x + 1, if u * v > 0. { y - 1 } else { y + 1 });
    let slope = u.abs().min(v.abs());
    let contrast = (v.abs() - slope) * dx + (u.abs() - slope) * dy + slope * diag;
    (a + 1.6 * contrast * (f32::from(needles) / 255.)).clamp(0., 255.)
}

// BC4 uses the same alpha encoder as BC3. Above the shared tail,
// include the actual end points and selector quantization in the fit.
fn decode(alpha: &[u8], n: usize, decoded: &mut [u8]) {
    let mut bytes = [0; 8];
    let fmt = texpresso::Format::Bc4;
    for y in (0..n).step_by(4) {
        for x in (0..n).step_by(4) {
            let start = y * n + x;
            let block = std::array::from_fn(|i| [alpha[start + i / 4 * n + i % 4], 0, 0, 255]);
            fmt.compress_block_masked(block, 0xffff, Default::default(), &mut bytes);
            for (i, p) in fmt.decompress_block(&bytes).iter().enumerate() {
                decoded[start + i / 4 * n + i % 4] = p[0];
            }
        }
    }
}

// Test all four quarter-texel phases against the material cutoff.
// At the boundary duplicate the edge texel, never borrow another branch.
fn filtered_area(decoded: &[u8], n: usize) -> f32 {
    const LIMIT: u16 = (TWIG_CUTOFF * 255. * 16.).ceil() as u16;
    // First index is always the texel with weight 3, then the neighbour.
    let samples = |n: usize| {
        (0..2 * n).map(move |i| {
            let center = i / 2;
            let other = if i.is_multiple_of(2) {
                center.saturating_sub(1)
            } else {
                (center + 1).min(n - 1)
            };
            (center, other)
        })
    };
    let mut hits = 0;
    for (y, v) in samples(decoded.len() / n) {
        for (x, u) in samples(n) {
            let at = |a: usize, b: usize| u16::from(decoded[b * n + a]);
            let sum = 9 * at(x, y) + 3 * (at(u, y) + at(x, v)) + at(u, v);
            hits += usize::from(sum >= LIMIT);
        }
    }
    hits as f32 / (4 * decoded.len()) as f32
}
