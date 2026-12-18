//! Bake at half the albedo resolution. The sources are cut-out photographs or
//! artwork without depth, so this is a relief estimate, not measured normals.
use super::{
    Image,
    relief::{Atlas, Grid, light},
};

const NEUTRAL: [u8; 4] = [128, 128, 255, 0];

pub(super) fn bake(atlas: &Image, layout: Atlas) -> Image {
    let image = atlas.half(sashiko_material_cook::mip::Filter::Cutout);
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
        .map(|(&pixel, &a)| a * (0.6 + light(pixel)))
        .collect::<Vec<_>>();
    let grid = Grid::Atlas(n, layout);
    let fine = grid.smooth(&relief, 1);
    let broad = grid.smooth(&fine, 2);
    let density = grid.smooth(&grid.smooth(&grid.smooth(&coverage, 1), 2), 4);
    Image::build(n, |x, y| {
        let [r, g, b, a] = image.at(x, y);
        if a < 4 {
            return NEUTRAL;
        }
        let [fx, fy] = grid.slope(&fine, x, y, 1);
        let [bx, by] = grid.slope(&broad, x, y, 3);
        let dx = 0.66 * fx + 0.48 * bx;
        let dy = 0.66 * fy + 0.48 * by;
        let inv = (1. + dx * dx + dy * dy).sqrt().recip();
        let encode = |t: f32| ((t * inv + 1.) * 127.5).round() as u8;
        let overlap = density[y * n + x];
        let occlusion = 1. - 0.32 * overlap * overlap;
        // Brown stems and the dead-twig quadrant should not glow like foliage.
        let green = (f32::from(g) - f32::from(b) + 0.8 * (f32::from(g) - f32::from(r))) / 52.;
        let transmission = if layout == Atlas::Sprays && x >= n / 2 && y >= n / 2 {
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
    // Only opacity is needed. Reduce it in place alongside the detail map.
    let mut coverage = Vec::with_capacity(detail.side * detail.side);
    for y in 0..detail.side {
        for x in 0..detail.side {
            let i = 2 * (y * atlas.side + x);
            let alpha = [i, i + 1, i + atlas.side, i + atlas.side + 1]
                .map(|j| u32::from(atlas.pixels[j][3]))
                .into_iter()
                .sum::<u32>();
            coverage.push(((alpha + 2) / 4) as u8);
        }
    }
    let mut prev = detail;
    let mut mip;
    while prev.side > 1 {
        mip = Image::build(prev.side / 2, |x, y| {
            let mut weighted = [0_u32; 4];
            let mut sum = 0;
            for (u, v) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (i, j) = (x * 2 + u, y * 2 + v);
                let a = u32::from(coverage[j * prev.side + i]);
                sum += a;
                for (w, value) in weighted.iter_mut().zip(prev.at(i, j)) {
                    *w += a * u32::from(value);
                }
            }
            coverage[y * (prev.side / 2) + x] = ((sum + 2) / 4) as u8;
            if sum == 0 {
                NEUTRAL
            } else {
                weighted.map(|c| ((c + sum / 2) / sum) as u8)
            }
        });
        bytes.extend_from_slice(mip.pixels.as_flattened());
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
        let detail = bake(&image, Atlas::Sprays);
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
