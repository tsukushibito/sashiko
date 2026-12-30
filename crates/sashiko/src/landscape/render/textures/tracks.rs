//! Accumulated wear and windrows on the immutable ground charts.
//! Resolve junctions before painting so neither the spline knots nor the
//! order of the strokes leave dark overlapping discs.
use super::*;
use crate::terrain::GroundTrack;

#[derive(Clone, Copy)]
struct Strip {
    at: [f32; 2],
    unit: [f32; 2],
    length: f32,
    width: f32,
    cart: bool,
}

impl Strip {
    fn distance(&self, x: f32, z: f32) -> f32 {
        let [u, v] = self.unit;
        let (a, b) = (x - self.at[0], z - self.at[1]);
        let along = (u * a + v * b).clamp(0., self.length);
        (a - along * u).hypot(b - along * v)
    }
}

struct Wear {
    distance: f32,
    width: f32,
    cart: bool,
}

impl Wear {
    fn sample(&self, x: f32, z: f32) -> [f32; 6] {
        let patch = noise(x * 0.61 + z * 0.32, z * 0.7);
        let grain = noise(2.38 * x, 2.57 * z);
        let fringe = noise(x * 0.23 + z * 0.18, z * 0.31 - x * 0.11);
        let side = self.distance + 0.06 * grain + 0.11 * patch;
        let shoulder = (side / self.width).clamp(0., 1.);
        let margin = ((self.width + 1.5 - side) / 1.4).clamp(0., 1.);
        let offset = if self.cart {
            GroundTrack::wheel_offset(self.width)
        } else {
            0.
        };
        let half = if self.cart { 0.40 } else { self.width * 0.85 };
        let wheel = (1. - ((self.distance - offset + 0.06 * patch) / half).powi(2)).max(0.);
        let verge = ((shoulder - 0.53) * 2.3).clamp(0., 1.);
        let scatter = (0.51 + 0.82 * patch + 0.6 * fringe + 0.36 * grain).clamp(0., 1.);
        // A discontinuous, stony crown between the grooves. Half-decayed
        // litter collects along the high edge, flecked with moss on the bank.
        let crown = if self.cart {
            (1.16 - side / offset).clamp(0., 1.)
        } else {
            0.
        };
        let loose = (0.29 + 0.48 * verge + 0.55 * crown + 0.44 * grain + 0.27 * patch
            - 0.72 * wheel)
            .clamp(0., 1.);
        let organic = ((0.055 + 0.78 * verge + 0.92 * crown) * scatter * (1. - wheel)).min(1.);
        let green = (0.4 + 0.73 * fringe - 0.52 * patch).clamp(0., 1.) * (verge + crown).min(1.);
        // The coarse colour grid only carries the broad trough. The
        // sharper boundary is the gravel/organic blend and the mesh itself.
        let stain = (1. - ((self.distance - offset) / (half + 0.15)).abs()).max(0.);
        let press = if self.cart { 0.56 } else { 0.16 };
        let tint = 1.01 - press * stain + 0.15 * patch + 0.14 * crown;
        [
            margin,
            loose,
            organic * (1. - green),
            organic * green,
            tint,
            press * wheel,
        ]
    }
}

impl Baked {
    pub(super) fn tracks(&mut self, ground: &Ground) -> Result<()> {
        // A project may reorder or omit either habitat rule.
        let palette = &ground.habitat.palette;
        let moss_layer = palette.iter().position(|m| m.rule == 3);
        let litter_layer = palette.iter().position(|m| m.rule == 4);
        let grid = ground.detail.base().grid();
        let [origin, _] = grid.bounds();
        let spacing = grid.spacing() / COVER_RATE as f32;
        let [w, h] = self.cells.map(|n| n * COVER_RATE);
        let mut strips = Vec::new();
        for lane in ground.scene.tracks.values() {
            for pair in lane.path.windows(2) {
                let [x, z] = pair[0];
                let [dx, dz] = [pair[1][0] - x, pair[1][1] - z];
                let length = dx.hypot(dz);
                let n = (length / 4.).ceil() as usize;
                for i in 0..n {
                    let a = i as f32 / n as f32;
                    strips.push(Strip {
                        at: [x + dx * a, z + dz * a],
                        unit: [dx / length, dz / length],
                        length: length / n as f32,
                        width: lane.radius,
                        cart: lane.cart,
                    });
                }
            }
        }
        // One row of scratch even on a kilometre-wide field.
        let mut row: Vec<Option<Wear>> = (0..w).map(|_| None).collect();
        for j in 0..h {
            let z = origin[1] + (j as f32 + 0.5) * spacing;
            let mut span = w..0_usize;
            for strip in &strips {
                let reach = strip.width + 1.9 + strip.length;
                if (z - strip.at[1]).abs() > reach {
                    continue;
                }
                let mid = strip.at[0] - origin[0];
                let first = ((mid - reach) / spacing) as usize;
                let end = (((mid + reach) / spacing).ceil() as usize).min(w);
                span.start = span.start.min(first);
                span.end = span.end.max(end);
                for (i, slot) in row.iter_mut().enumerate().take(end).skip(first) {
                    let x = origin[0] + (i as f32 + 0.5) * spacing;
                    let d = strip.distance(x, z);
                    if d < strip.width + 1.9
                        && slot
                            .as_ref()
                            .is_none_or(|s| d / strip.width < s.distance / s.width)
                    {
                        *slot = Some(Wear {
                            distance: d,
                            width: strip.width,
                            cart: strip.cart,
                        });
                    }
                }
            }
            for i in span {
                let Some(wear) = row[i].take() else { continue };
                let x = origin[0] + (i as f32 + 0.5) * spacing;
                let k = 4 * ((h - 1 - j) * w + i);
                if self.cover[k] != 0 {
                    continue;
                }
                let [amount, grit, litter, moss, tint, press] = wear.sample(x, z);
                let byte = |v: f32| (255. * v + 0.5) as u8;
                let mix = |old: u8, value: f32| {
                    byte(f32::from(old) / 255. * (1. - amount) + value * amount)
                };
                self.cover[k + 2] = mix(self.cover[k + 2], (2. * grit).min(1.));
                self.cover[k + 3] = mix(self.cover[k + 3], (2. * grit - 1.).max(0.));
                let litter = if litter_layer.is_some() { litter } else { 0. };
                let moss = if moss_layer.is_some() { moss } else { 0. };
                let deposit = amount * (litter + moss);
                let layer = |old: u8, c| {
                    let v = if Some(c) == moss_layer {
                        moss
                    } else if Some(c) == litter_layer {
                        litter
                    } else {
                        0.
                    };
                    byte(f32::from(old) / 255. * (1. - deposit) + amount * v)
                };
                for c in 0..4 {
                    self.habitat[k + c] = layer(self.habitat[k + c], c);
                }
                self.extra[k] = layer(self.extra[k], 4);
                self.extra[k + 1] = (f32::from(self.extra[k + 1]) * (1. - amount * press)) as u8;
                // Integrate all four subsamples of this larger texel.
                let n = 4 * ((h / 2 - 1 - j / 2) * (w / 2) + i / 2);
                for c in &mut self.color[n..n + 3] {
                    *c = (f32::from(*c) * (1. + amount * (tint - 1.) * 0.25) + 0.5) as u8;
                }
                self.landscape(palette, &ground.detail, i / 2, j / 2)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_cuts_keep_the_crown_and_single_treads_press_the_middle() {
        let lane = |cart, distance| {
            Wear {
                distance,
                width: 2.,
                cart,
            }
            .sample(0., 0.)
        };
        let center = lane(true, 0.);
        let wheel = lane(true, GroundTrack::wheel_offset(2.));
        assert!(wheel[1] < center[1] && wheel[4] < center[4] && wheel[5] > 0.5);
        assert_eq!(center[5], 0.);
        assert!(lane(false, 0.)[5] > lane(false, 0.78)[5]);
        assert_eq!(lane(false, 5.)[0], 0.);
    }

    #[test]
    fn distances_include_end_caps_and_ignore_subdivision() {
        let strip = Strip {
            at: [0., 0.],
            unit: [0.6, 0.8],
            length: 5.,
            width: 2.,
            cart: true,
        };
        let first = Strip {
            length: 2.5,
            ..strip
        };
        let second = Strip {
            at: [1.5, 2.],
            ..first
        };
        assert!((strip.distance(6., 8.) - 5.).abs() < 1e-6);
        for x in [-2., 0., 2., 4.] {
            let nearest = first.distance(x, 3.).min(second.distance(x, 3.));
            assert!((nearest - strip.distance(x, 3.)).abs() < 1e-6);
        }
    }
}
