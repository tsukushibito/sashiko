//! Prepare the four independent cutouts used by every leaf material.
use super::{Image, TWIG_ALPHA};
use sashiko_vegetation_cook::tree::STEM_V;

impl Image {
    pub(super) fn atlas(&self, side: usize) -> Self {
        let half = side / 2;
        let gutter = half / 48;
        let local = |i: usize| {
            let k = i % half;
            let start = i / half * (self.side / 2);
            let t = k.saturating_sub(gutter).min(half - 2 * gutter - 1);
            let coord = start + t * (self.side / 2) / (half - 2 * gutter);
            (coord, k < gutter || k >= half - gutter)
        };
        // Find the stem in each source image once, before filtering. Only
        // translate the lower portion so the outer leaves keep their margins.
        let stem_v = (STEM_V * half as f32) as usize;
        let offset: [isize; 4] = std::array::from_fn(|k| {
            let mid = k % 2 * half + half / 2;
            let (py, _) = local(k / 2 * half + stem_v);
            let mut range = (mid - half / 16..mid + half / 16)
                .filter(|&x| self.at(local(x).0, py)[3] >= TWIG_ALPHA);
            let first = range.next()?;
            let last = range.next_back().unwrap_or(first);
            let shift = (first + last).div_ceil(2);
            Some(shift as isize - mid as isize)
        })
        .map(|d| d.unwrap_or_default());
        Self::build(side, |x, y| {
            let k = y / half * 2 + x / half;
            let weight = ((y % half) as f32 / half as f32 * 4. - 2.5).clamp(0., 1.);
            let dx = (offset[k] as f32 * weight).round() as isize;
            let shift = (x % half).saturating_add_signed(dx).min(half - 1);
            let (px, u) = local(x / half * half + shift);
            let (py, v) = local(y);
            let mut color = self.at(px, py);
            if u || v || x % half < gutter || x % half >= half - gutter {
                color[3] = 0;
            }
            if color[3] < 12 {
                // A transparent border with a plausible underlying hue
                // avoids black fringes in bilinearly sampled leaf cards.
                color = if x >= half && y >= half {
                    [95, 68, 45, 0]
                } else {
                    [66, 101, 29, 0]
                };
            }
            color
        })
    }

    pub(super) fn filter_sprays(&mut self, parent: &Image) {
        self.preserve_coverage::<4>(parent, 2);
        self.keep_stems();
    }

    // A stem is often one or two percent of the card. At low resolutions
    // global coverage preservation can sacrifice that entire connection.
    // Within its narrow root band, keep the closest covered texels above the
    // cutoff. Don't extend the footprint, fill empty cells or affect the tips.
    fn keep_stems(&mut self) {
        let n = self.side / 2;
        if !(8..=64).contains(&n) {
            return;
        }
        for (i, row) in self.pixels.chunks_exact_mut(n).enumerate() {
            if i / 2 % n < n * 3 / 4 {
                continue;
            }
            let mid = n / 2;
            let width = (n / 16).max(1);
            let stem = &mut row[mid - width..mid + width];
            let peak = stem.iter().map(|p| p[3]).max().unwrap();
            if peak >= 8 {
                for p in stem {
                    if p[3] >= peak.div_ceil(2) {
                        p[3] = p[3].max(TWIG_ALPHA + 30);
                    }
                }
            }
        }
    }

    pub(super) fn preserve_coverage<const CELLS: usize>(&mut self, parent: &Image, columns: usize) {
        self.fit_alpha::<CELLS>(parent, columns, None);
    }

    /// The first eight woodland cells contain individual blades,
    /// including needles with an entirely geometric silhouette. The
    /// remaining cells contain area-filtered sprays. Ordinary cutout
    /// atlases (including grass) always use the same quantile fit.
    pub(super) fn preserve_woodland(&mut self, parent: &Image) {
        self.fit_alpha::<16>(parent, 4, Some(8));
    }

    fn fit_alpha<const CELLS: usize>(
        &mut self,
        parent: &Image,
        columns: usize,
        mixed: Option<usize>,
    ) {
        // Each quadrant represents a different twig. Counting them as one
        // mask favours dense sprays at the expense of finer silhouettes.
        let cell = |i: usize, n: usize| (i / (n * n / columns)) * columns + (i % n) / (n / columns);
        let mut wanted = [0usize; CELLS];
        let mut histogram = [[0usize; 256]; CELLS];
        for (i, p) in parent.pixels.iter().enumerate() {
            wanted[cell(i, parent.side)] += usize::from(p[3] >= TWIG_ALPHA);
        }
        for (i, p) in self.pixels.iter().enumerate() {
            histogram[cell(i, self.side)][p[3] as usize] += 1;
        }
        let factors: [f32; CELLS] = std::array::from_fn(|k| {
            let target = (wanted[k] + 2) / 4;
            if target == 0
                || mixed.is_some_and(|cutouts| {
                    k >= cutouts || histogram[k][255] == (self.side / columns).pow(2)
                })
            {
                return 1.;
            }
            let mut sum = 0;
            for threshold in (1..=255).rev() {
                sum += histogram[k][threshold];
                if sum >= target {
                    // Avoid amplifying isolated subpixel noise by an unbounded amount.
                    return (f32::from(TWIG_ALPHA) / threshold as f32).clamp(0.65, 1.65);
                }
            }
            1.
        });
        for (i, pixel) in self.pixels.iter_mut().enumerate() {
            if pixel[3] == 0 {
                // Preserve the hidden gutter tint across bilinear samples.
                let [r, g, b, _] = parent.at(2 * (i % self.side), 2 * (i / self.side));
                *pixel = [r, g, b, 0];
            } else {
                pixel[3] = (pixel[3] as f32 * factors[cell(i, self.side)]).round() as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_material_cook::mip::Filter;
    #[test]
    fn opaque_cells_in_grass_keep_the_same_cutout_scale_as_their_neighbours() {
        let parent = Image::build(64, |x, y| {
            [32, 81, 35, if x < 16 || y < 8 { 255 } else { 0 }]
        });
        let mut next = parent.half(Filter::Cutout);
        next.preserve_coverage::<16>(&parent, 4);
        assert!(next.pixels[0][3] < 255);
        assert_eq!(next.pixels[0], next.pixels[9]);
    }
    #[test]
    fn a_solid_needle_remains_solid_under_minification() {
        let mut parent = Image::build(64, |_, y| [32, 81, 35, if y < 32 { 255 } else { 0 }]);
        while parent.side > 4 {
            let mut next = parent.half(Filter::Cutout);
            next.preserve_woodland(&parent);
            assert!(
                next.pixels[..next.pixels.len() / 2]
                    .iter()
                    .all(|p| p[3] == 255)
            );
            parent = next;
        }
    }
    #[test]
    fn unresolved_sprays_keep_projected_area_instead_of_a_threshold() {
        let parent = Image::build(64, |x, y| {
            [87, 95, 48, if (x + y) % 2 == 0 { 208 } else { 0 }]
        });
        let mut next = parent.half(Filter::Cutout);
        next.preserve_woodland(&parent);
        for row in next.pixels.chunks_exact(next.side).skip(next.side / 2) {
            assert!(row.iter().all(|v| v[3] == 104));
        }
        assert_ne!(next.pixels[0][3], 104);
    }
    #[test]
    fn offset_stems_meet_the_card_base_in_each_atlas_cell() {
        let image = Image::build(512, |x, y| {
            let cell = y / 256 * 2 + x / 256;
            let mid = [120, 134, 132, 121][cell];
            if (x % 256).abs_diff(mid) <= 2 {
                [60, 125, 32, 255]
            } else {
                [0; 4]
            }
        });
        let atlas = image.atlas(512);
        for k in 0..4 {
            let x = k % 2 * 256 + 128;
            let y = k / 2 * 256 + (STEM_V * 256.) as usize;
            assert!(atlas.at(x, y)[3] >= TWIG_ALPHA);
            assert!(atlas.at(x - 1, y)[3] >= TWIG_ALPHA);
        }
    }

    #[test]
    fn other_sprays_do_not_affect_a_sparse_quadrants_coverage() {
        let make = |other| {
            Image::build(128, |x, y| {
                let a = if x < 64 && y < 64 {
                    if x % 3 == 0 { 230 } else { 0 }
                } else {
                    other
                };
                [60, 125, 32, a]
            })
            .downsample(Filter::Cutout)
        };
        let empty = make(0);
        let full = make(255);
        for y in 0..32 {
            for x in 0..32 {
                assert_eq!(empty.at(x, y), full.at(x, y));
            }
        }
    }

    #[test]
    fn thin_stems_survive_without_filling_a_transparent_gutter() {
        let atlas = Image::build(256, |x, y| {
            if x == 63 && (96..124).contains(&y) {
                [80, 76, 40, 255]
            } else {
                [0; 4]
            }
        });
        let mip = atlas
            .downsample(Filter::Cutout)
            .downsample(Filter::Cutout)
            .downsample(Filter::Cutout);
        assert!(mip.at(7, 14)[3] >= TWIG_ALPHA);
        assert_eq!(mip.at(6, 14)[3], 0);
        assert_eq!(mip.at(8, 14)[3], 0);
        assert_eq!(mip.at(7, 11)[3], 0);
        assert_eq!(mip.at(23, 30)[3], 0);
    }

    #[test]
    fn foliage_averages_linear_light_without_black_gutters() {
        let atlas = Image::build(8, |x, y| match (x, y) {
            (0, 0) => [255; 4],
            (1, 0) => [0, 0, 0, 255],
            _ => [35, 91, 28, 0],
        });
        let mip = atlas.downsample(Filter::Cutout);
        assert_eq!(&mip.at(0, 0)[..3], &[188; 3]);
        assert_eq!(mip.at(3, 3), [35, 91, 28, 0]);
    }

    #[test]
    fn masking_ignores_hidden_rgb_and_pads_all_cells() {
        let mut leaf = Image::build(128, |_, _| [60, 125, 32, 255]);
        leaf.pixels[0] = [255, 0, 0, 0];
        assert_eq!(leaf.half(Filter::Cutout).pixels[0], [60, 125, 32, 191]);
        let atlas = leaf.atlas(256);
        assert_eq!(atlas.at(127, 55)[3], 0);
        assert_eq!(atlas.at(129, 55)[3], 0);
        assert_eq!(atlas.at(132, 55)[3], 255);
        assert_eq!(
            atlas.mips(Filter::Cutout).len(),
            (256 * 256 * 4 - 1) / 3 * 4
        );
    }
}
