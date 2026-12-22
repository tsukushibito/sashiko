//! Shared substrate channels for static terrain with streamed VT inputs.
//! Decode in ground_compact_site before evaluating the substrate.
use super::{Baked, COVER_RATE};

/// Bilinear taps on the coarse grid, clamped at world edges.
fn taps(side: usize, width: usize) -> Vec<(usize, usize, f32)> {
    (0..width)
        .map(|i| {
            let u = ((i as f32 + 0.5) * side as f32 / width as f32 - 0.5).max(0.);
            let j = u as usize;
            (j, (j + 1).min(side - 1), u - j as f32)
        })
        .collect()
}

impl Baked {
    /// Expand only the two static raster inputs. The VT archive, river,
    /// grass suitability and reflection grid retain their own layouts.
    pub(in crate::landscape::render) fn apply_apron(&mut self, fringe: &[u8]) -> super::Result<()> {
        let n = self.apron_width;
        if n * n != fringe.len() || self.cells[0] != self.cells[1] || n == 0 {
            return Err("incompatible contact field".into());
        }
        let filter = |bytes: &[u8], side: usize, target: [Option<u8>; 4]| {
            let taps = taps(side, n);
            let data = bytes.as_chunks::<4>().0;
            let mut out = Vec::with_capacity(4 * n * n);
            for (row, &(y0, y1, v)) in taps.iter().enumerate() {
                for (col, &(x0, x1, u)) in taps.iter().enumerate() {
                    let cover = f32::from(fringe[row * n + col]) / 255.;
                    for (k, &goal) in target.iter().enumerate() {
                        let line = |y: usize| {
                            let a = f32::from(data[y * side + x0][k]);
                            let b = f32::from(data[y * side + x1][k]);
                            a + (b - a) * u
                        };
                        let top = line(y0);
                        let base = top + (line(y1) - top) * v;
                        let value = goal.map_or(base, |g| base + (f32::from(g) - base) * cover);
                        out.push((value + 0.5) as u8);
                    }
                }
            }
            out
        };
        self.cover = filter(
            &self.cover,
            self.cells[0] * COVER_RATE,
            [None, Some(0), Some(255), Some(255)],
        );
        self.color = filter(
            &self.color,
            self.cells[0] * 2,
            [Some(196), Some(218), Some(252), None],
        );
        Ok(())
    }

    // Static paged terrain does not need rut depth on the GPU after
    // placement and reflection baking. The bed uses cover.rba and tint.rgb.
    // Preserve all five layers for the producer. Only their sum survives
    // the final blend with the mineral bed.
    pub(super) fn pack_static_site(&mut self) {
        let [w, h] = self.cells.map(|n| n * COVER_RATE);
        // The bank factor is 0.8 * wetness (0..204). Bias it by 51
        // so the dry side can carry a negative brightness correction.
        const ZERO: u8 = 51;
        let (tw, th) = (w / 2, h / 2);
        let grid = self.cover.as_chunks_mut::<4>().0;
        let tint = self.color.as_chunks_mut::<4>().0;

        // Mark the one-texel collar of each wet sample in the spare
        // channels. A bilinear footprint containing water must never see
        // a correction. Its four tint taps also need unbiased brightness.
        for p in grid.iter_mut() {
            p[1] = 0;
        }
        for p in tint.iter_mut() {
            p[3] = ZERO / 2;
        }
        for (i, p) in self.extra.as_chunks::<4>().0.iter().enumerate() {
            if p[3] == 0 {
                continue;
            }
            let (x, y) = (i % w, i / w);
            for j in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for k in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    grid[j * w + k][1] = 1;
                }
            }
            for j in (y / 2).saturating_sub(1)..=(y / 2 + 1).min(th - 1) {
                for k in (x / 2).saturating_sub(1)..=(x / 2 + 1).min(tw - 1) {
                    tint[j * tw + k][3] = 0;
                }
            }
        }

        let light = |i: usize| u16::from(self.extra[4 * i + 1]);
        for y in 0..th {
            for x in 0..tw {
                let alpha = &mut tint[y * tw + x][3];
                let i = 2 * (y * w + x);
                // A wider low-pass on dry land keeps the correction
                // smooth between tint texels. Preserve the bank contour.
                let mean = if *alpha != 0 && x > 0 && x + 1 < tw && y > 0 && y + 1 < th {
                    let row = |i: usize| light(i - 1) + light(i) + light(i + 1) + light(i + 2);
                    (row(i - w) + row(i) + row(i + w) + row(i + w * 2) + 8) / 16
                } else {
                    (light(i) + light(i + 1) + light(i + w) + light(i + w + 1) + 2) / 4
                };
                *alpha = alpha.saturating_add(mean as u8);
            }
        }

        // At a grid texel centre, bilinear filtering gives the nearest
        // tint sample 3/4 weight per axis. Only the difference is stored.
        let base = |x: usize, y: usize| u16::from(tint[y * tw + x][3]);
        let neighbour = |i: usize, n: usize| {
            if i.is_multiple_of(2) {
                (i / 2).saturating_sub(1)
            } else {
                (i / 2 + 1).min(n - 1)
            }
        };
        let masks = self.habitat.as_chunks::<4>().0;
        for y in 0..h {
            let b = y / 2;
            let d = neighbour(y, th);
            for x in 0..w {
                let i = y * w + x;
                let p = &mut grid[i];
                if p[1] == 0 {
                    let a = x / 2;
                    let c = neighbour(x, tw);
                    let estimate =
                        (9 * base(a, b) + 3 * (base(c, b) + base(a, d)) + base(c, d) + 8) / 16;
                    p[0] = ZERO - estimate.saturating_sub(light(i)).min(u16::from(ZERO)) as u8;
                } else {
                    p[0] += ZERO;
                }
                p[1] = masks[i]
                    .iter()
                    .copied()
                    .fold(self.extra[4 * i], u8::saturating_add);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Result;
    use super::*;
    use crate::terrain::GridSpec;

    #[test]
    fn expanded_talus_matches_gravel_and_leaves_bank_and_light_alone() -> Result<()> {
        let mut b = Baked::new(
            GridSpec {
                origin: [0, 0],
                spacing_mm: 8000,
                tile_cells: 1,
                tiles: [1, 1],
            }
            .try_into()?,
        )?;
        for q in b.cover.as_chunks_mut::<4>().0 {
            *q = [103, 200, 0, 0];
        }
        for q in b.color.as_chunks_mut::<4>().0 {
            *q = [74, 82, 103, 151];
        }
        b.apron_width = 8;
        assert!(b.apply_apron(&[255; 63]).is_err());
        let mut talus = [0; 64];
        talus[0] = 255;
        talus[7] = 128;
        talus[63] = 255;
        b.apply_apron(&talus)?;
        let cover = b.cover.as_chunks::<4>().0;
        let tint = b.color.as_chunks::<4>().0;
        for i in [0, 63] {
            assert_eq!(cover[i], [103, 0, 255, 255]);
            assert_eq!(tint[i], [196, 218, 252, 151]);
        }
        assert_eq!(cover[7], [103, 100, 128, 128]);
        assert_eq!(cover[8], [103, 200, 0, 0]);
        assert_eq!(tint[8], [74, 82, 103, 151]);
        Ok(())
    }

    #[test]
    fn static_site_preserves_bank_weights_and_producer_inputs() -> Result<()> {
        let mut b = Baked::new(
            GridSpec {
                origin: [0, 0],
                spacing_mm: 500,
                tile_cells: 1,
                tiles: [2, 1],
            }
            .try_into()?,
        )?;
        for (i, p) in b.extra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            p.copy_from_slice(&[5, i as u8, 3, 4]);
        }
        b.habitat[..8].copy_from_slice(&[1, 2, 3, 4, 250, 1, 2, 3]);
        b.cover[..4].copy_from_slice(&[204, 11, 22, 33]);
        b.color[..4].copy_from_slice(&[23, 45, 67, 255]);
        let inputs = (b.habitat.clone(), b.extra.clone());
        b.pack_static_site();
        assert_eq!(&b.cover[..4], &[255, 15, 22, 33]);
        assert_eq!(b.cover[5], 255);
        assert_eq!(&b.color[..4], &[23, 45, 67, 5]);
        assert_eq!(b.color[7], 7);
        assert_eq!(b.color[31], 27);
        assert_eq!((b.habitat, b.extra), inputs);
        Ok(())
    }

    #[test]
    fn brightness_correction_tracks_full_resolution_and_stops_before_water() -> Result<()> {
        let mut b = Baked::new(
            GridSpec {
                origin: [0, 0],
                spacing_mm: 500,
                tile_cells: 1,
                tiles: [4, 4],
            }
            .try_into()?,
        )?;
        for (i, p) in b.extra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            p[1] = if i % 2 == 0 { 136 } else { 144 };
        }
        let wet = 7 * 16 + 5;
        b.cover[4 * wet] = 80;
        b.extra[4 * wet + 3] = 100;
        b.pack_static_site();
        for y in 0..16usize {
            for x in 0..16usize {
                let i = y * 16 + x;
                let r = b.cover[i * 4];
                if i == wet {
                    assert_eq!(r, 51 + 80);
                } else if x.abs_diff(5) <= 1 && y.abs_diff(7) <= 1 {
                    assert_eq!(r, 51);
                } else {
                    assert!(r <= 51);
                }
                if x >= 12 {
                    let alpha = b.color[4 * ((y / 2) * 8 + x / 2) + 3];
                    assert_eq!(alpha, 165);
                    assert_eq!(alpha - 51 + r, b.extra[4 * i + 1]);
                }
            }
        }
        Ok(())
    }
}
