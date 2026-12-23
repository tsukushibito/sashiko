//! Tileable bark relief from the same source as the albedo. Narrow cracks
//! and broad ridges share one tangent-space normal texture at runtime.
use super::{
    Image,
    relief::{Grid, light},
};
use sashiko_vegetation_cook::Vec3;

/// The pinned sugi source is very red. Weather exposed fibres towards a
/// grey brown, retaining more of the warm colour in recessed streaks.
/// Bake only the albedo, keeping normal/roughness and all mip filters intact.
pub(super) fn weather_cedar(tile: &mut Image) {
    for pixel in &mut tile.pixels {
        let value = 255. * light(*pixel);
        let chroma = (0.52 - value * 0.003).clamp(0.12, 0.4);
        let grey = (value - 95.) * 1.23 + 102.;
        for channel in &mut pixel[..3] {
            *channel = (grey + (f32::from(*channel) - value) * chroma).round() as u8;
        }
    }
}

fn encode(v: Vec3) -> [u8; 4] {
    let [x, y, z] = v
        .normalize_or_zero()
        .to_array()
        .map(|s| ((s + 1.) * 127.5).round() as u8);
    [x, y, z, 255]
}

pub(super) fn bake(bark: &Image) -> (Image, Image) {
    let n = bark.side;
    let fine = bark.pixels.iter().copied().map(light).collect::<Vec<_>>();
    let normal = relief(n, &fine);
    let orm = Image::build(n, |x, y| {
        [255, (232. - fine[y * n + x] * 44.) as u8, 0, 255]
    });
    (normal, orm)
}

pub(super) fn relief(n: usize, fine: &[f32]) -> Image {
    let grid = Grid::Tile(n);
    let medium = grid.smooth(fine, 1);
    let broad = grid.smooth(&medium, 2);
    Image::build(n, |x, y| {
        let [fx, fy] = grid.slope(fine, x, y, 1);
        let [mx, my] = grid.slope(&medium, x, y, 2);
        let [bx, by] = grid.slope(&broad, x, y, 4);
        let gradient = |f: f32, m: f32, b: f32| 1.8 * f + 1.25 * m + 0.8 * b;
        encode(Vec3::new(gradient(fx, mx, bx), gradient(fy, my, by), 1.))
    })
}

/// Accumulate the original unit vectors. Normalize only on output so that
/// repeated integer truncation cannot tilt the coarsest levels of the pyramid.
pub(super) fn mips(normal: &Image) -> Vec<u8> {
    let mut n = normal.side;
    let mut bytes = Vec::with_capacity(n * n * 6);
    bytes.extend_from_slice(normal.pixels.as_flattened());
    let mut sums = normal
        .pixels
        .iter()
        .map(|&[r, g, b, _]| Vec3::from([r, g, b].map(|u| f32::from(u) - 127.5)))
        .collect::<Vec<_>>();
    while n > 1 {
        let side = n / 2;
        for y in 0..side {
            for x in 0..side {
                let i = 2 * (y * n + x);
                let sum = sums[i] + sums[i + 1] + sums[i + n] + sums[i + n + 1];
                sums[y * side + x] = sum;
                bytes.extend(encode(sum));
            }
        }
        n = side;
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_bark_stays_flat_with_no_synthetic_ridges() {
        let bark = Image::build(32, |_, _| [96, 78, 62, 255]);
        let (normals, _) = bake(&bark);
        assert!(
            mips(&normals)
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[0].abs_diff(128) <= 1 && p[1].abs_diff(128) <= 1 && p[2] == 255)
        );
    }

    #[test]
    fn grooves_repeat_across_the_seam_and_mips_remain_unit_length() {
        let bark = Image::build(32, |x, _| {
            if x == 31 {
                [0, 0, 0, 255]
            } else {
                [150, 150, 150, 255]
            }
        });
        let (normals, _) = bake(&bark);
        assert!(normals.at(0, 0)[0] < 100);
        assert!(normals.at(30, 0)[0] > 155);
        let bytes = mips(&normals);
        assert_eq!(bytes.len(), (32 * 32 * 4 - 1) / 3 * 4);
        for p in bytes.as_chunks::<4>().0 {
            let len = p[..3]
                .iter()
                .map(|&v| (f32::from(v) / 127.5 - 1.).powi(2))
                .sum::<f32>()
                .sqrt();
            assert!((len - 1.).abs() < 0.007);
        }
    }
}
