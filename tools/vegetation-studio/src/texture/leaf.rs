//! Bake at half the albedo resolution. The sources are cut-out photographs or
//! artwork without depth, so this is a relief estimate, not measured normals.
use super::Image;

const NEUTRAL: [u8; 4] = [128, 128, 255, 0];

fn neighbours(i: usize, step: usize, side: usize) -> [usize; 2] {
    let start = (i / (side / 2)) * (side / 2);
    [
        i.saturating_sub(step).max(start),
        (i + step).min(start + side / 2 - 1),
    ]
}

// Separable binomial filtering, clamped within each of the four sprays.
fn smooth(input: &[f32], side: usize, step: usize) -> Vec<f32> {
    let pass = |src: &[f32], stride: usize| {
        (0..src.len())
            .map(|i| {
                let coord = (i / stride) % side;
                let [lo, hi] = neighbours(coord, step, side);
                let base = i - coord * stride;
                (src[base + stride * lo] + 2. * src[i] + src[base + stride * hi]) * 0.25
            })
            .collect::<Vec<_>>()
    };
    pass(&pass(input, 1), side)
}

pub(super) fn bake(atlas: &Image) -> Image {
    let image = atlas.downsample(false);
    let n = image.side;
    let coverage = image
        .pixels
        .iter()
        .map(|p| f32::from(p[3]) / 255.)
        .collect::<Vec<_>>();
    let relief = image
        .pixels
        .iter()
        .zip(&coverage)
        .map(|(&[r, g, b, _], &a)| {
            let light = (f32::from(r) + 2. * f32::from(g) + f32::from(b)) / 1020.;
            a * (0.6 + light)
        })
        .collect::<Vec<_>>();
    let fine = smooth(&relief, n, 1);
    let broad = smooth(&fine, n, 2);
    let density = smooth(&smooth(&smooth(&coverage, n, 1), n, 2), n, 4);
    Image::build(n, |x, y| {
        let [r, g, b, a] = image.at(x, y);
        if a < 4 {
            return NEUTRAL;
        }
        let gradient = |field: &[f32], step| {
            let [l, r] = neighbours(x, step, n);
            let [t, b] = neighbours(y, step, n);
            [
                field[y * n + l] - field[y * n + r],
                field[t * n + x] - field[b * n + x],
            ]
        };
        let [fx, fy] = gradient(&fine, 1);
        let [bx, by] = gradient(&broad, 3);
        let dx = 0.66 * fx + 0.48 * bx;
        let dy = 0.66 * fy + 0.48 * by;
        let inv = (1. + dx * dx + dy * dy).sqrt().recip();
        let encode = |t: f32| ((t * inv + 1.) * 127.5).round() as u8;
        let overlap = density[y * n + x];
        let occlusion = 1. - 0.32 * overlap * overlap;
        // Brown stems and the dead-twig quadrant should not glow like foliage.
        let green = (f32::from(g) - f32::from(b) + 0.8 * (f32::from(g) - f32::from(r))) / 52.;
        let transmission = if x >= n / 2 && y >= n / 2 {
            0.
        } else {
            green.clamp(0., 1.) * (0.48 + f32::from(g) * 0.0018) * (1. - overlap * 0.23)
        };
        [
            encode(dx),
            encode(dy),
            (occlusion * 255.).round() as u8,
            (transmission * 255.).round() as u8,
        ]
    })
}

/// Weight all four channels by *color* coverage. A is transmission, never
/// opacity. Preserve thin needles at distance and naturally attenuate XY.
pub(super) fn mips(detail: &Image, atlas: &Image) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(detail.side * detail.side * 6);
    bytes.extend_from_slice(detail.pixels.as_flattened());
    let mut coverage = atlas.downsample(false);
    let mut prev = detail;
    let mut mip;
    while prev.side > 1 {
        mip = Image::build(prev.side / 2, |x, y| {
            let mut weighted = [0_u32; 4];
            let mut sum = 0;
            for (u, v) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (i, j) = (x * 2 + u, y * 2 + v);
                let a = u32::from(coverage.at(i, j)[3]);
                sum += a;
                for (w, value) in weighted.iter_mut().zip(prev.at(i, j)) {
                    *w += a * u32::from(value);
                }
            }
            if sum == 0 {
                NEUTRAL
            } else {
                weighted.map(|c| ((c + sum / 2) / sum) as u8)
            }
        });
        bytes.extend_from_slice(mip.pixels.as_flattened());
        coverage = coverage.downsample(false);
        prev = &mip;
    }
    bytes
}

impl Image {
    pub fn leaf_normal(&self) -> Self {
        Self::build(self.side, |x, y| {
            let [r, g, _, _] = self.at(x, y);
            let [dx, dy] = [r, g].map(|c| f32::from(c) / 127.5 - 1.);
            let z = (1. - dx * dx - dy * dy).max(0.).sqrt();
            [r, g, ((z + 1.) * 127.5).round() as u8, 255]
        })
    }

    pub fn leaf_orm(&self) -> Self {
        Self::build(self.side, |x, y| [self.at(x, y)[2], 255, 0, 255])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_produce_curvature_and_dead_sprays_reject_transmission() {
        let image = Image::build(128, |x, y| {
            if (16..48).contains(&(x % 64)) && (16..48).contains(&(y % 64)) {
                [85, 155, 44, 255]
            } else {
                [0; 4]
            }
        });
        let detail = bake(&image);
        let [l, _, _, _] = detail.at(8, 14);
        let [r, _, _, _] = detail.at(23, 14);
        assert!(l < 118 && r > 138);
        assert!(detail.at(15, 15)[2] < detail.at(8, 14)[2]);
        assert!(detail.at(15, 15)[3] > 70);
        assert_eq!(detail.at(47, 47)[3], 0);
        assert_eq!(detail.at(30, 15), NEUTRAL);
    }

    #[test]
    fn coverage_not_transmission_selects_the_surviving_normal() {
        let atlas = Image::build(8, |x, y| [0, 0, 0, if x < 2 && y < 2 { 255 } else { 0 }]);
        let detail = Image::build(4, |x, y| {
            if x + y == 0 {
                [180, 90, 200, 0]
            } else {
                [60, 55, 130, 255]
            }
        });
        let bytes = mips(&detail, &atlas);
        assert_eq!(&bytes[64..68], &[180, 90, 200, 0]);
        assert_eq!(&bytes[68..72], &NEUTRAL);
    }
}
