//! Filter the same sub-sites used by the geometric LODs into the
//! terrain chart. No camera-dependent state belongs in this texture.
use super::{FAR, Field, Grass, Prototype, Site, rotate};
use crate::vegetation::grass::blade::Part;

impl Field {
    pub(super) fn project(
        &mut self,
        grass: &Grass,
        dirty: &[bool],
        [w, h]: [usize; 2],
        step: f32,
        extra: &[u8],
    ) {
        let dim = self.dim;
        // A projection sample straddles up to four quarter metres. Finish
        // placement first, then rebuild including the dirty one-metre halo.
        for (i, _) in dirty.iter().enumerate().filter(|(_, v)| **v) {
            let (x, z) = (i % dim[0], i / dim[0]);
            let xs = pixels(x, step, w);
            let ys = pixels(z, step, h);
            if xs.is_empty() || ys.is_empty() {
                continue;
            }
            let sample = |u: usize, v: usize| {
                let cell = &self.cells[(v / 4) * dim[0] + u / 4];
                let site = cell.sites[u % 4 + 4 * (v % 4)];
                let stand = &grass.stands[site.kind as usize];
                stand.footprint.sample(site, u, v, cell.turn)
            };
            // Include the adjacent centres for continuity on metre boundaries.
            let tile: [[[_; 4]; 6]; 6] = std::array::from_fn(|j| {
                let v = (4 * z + j).saturating_sub(1).min(dim[1] * 4 - 1);
                std::array::from_fn(|k| {
                    sample((4 * x + k).saturating_sub(1).min(dim[0] * 4 - 1), v)
                })
            });
            let local = |k: usize, m: usize| ((k as f32 + 0.5) * step - m as f32) * 4.;
            for j in ys {
                for k in xs.clone() {
                    let at = 4 * ((h - 1 - j) * w + k);
                    let (u, v) = (local(k, x), local(j, z));
                    let mut texel = filter(&tile, u, v);
                    if texel[3] > 0 {
                        // Restore within-site variation from the original leaves
                        // and the same ground microclimate used by placement.
                        let cell = &self.cells[i];
                        let site = cell.sites[(u as usize).min(3) + 4 * (v as usize).min(3)];
                        let fp = &grass.stands[site.kind as usize].footprint;
                        let fine = fp.detail(4. * x as f32 + u, 4. * z as f32 + v, cell.turn);
                        let local = (f32::from(extra[at + 1]) - 140.) / 70.;
                        let light = 1. + 0.18 * fine + 0.15 * local;
                        for c in &mut texel[..3] {
                            *c = (f32::from(*c) * light).round() as u8;
                        }
                    }
                    self.far[at..at + 4].copy_from_slice(&texel);
                }
            }
        }
    }
}

// A stand covers one to four metres, but every placement site covers
// 25 cm. Integrate the area in the same square-law space as ground_cover,
// once at registration. Premultiply so transparent soil cannot darken
// grass when the field is resampled. No extra texture or per-frame work.
pub(in crate::landscape::render::meadow) struct Footprint {
    side: usize,
    pixels: Vec<[f32; 4]>,
    residual: Vec<i8>,
    height: f32,
}
impl Footprint {
    pub(in crate::landscape::render::meadow) fn from_stand(proto: &Prototype<'_>) -> Self {
        let mut count = 0usize;
        let mut height = 0.;
        for axis in proto.axes.iter().filter(|a| a.part == Part::Leaf) {
            let [a, b, c] = axis.curve;
            height += a.y().max(b.y()).max(c.y());
            count += 1;
        }
        Self::new(
            proto.footprint,
            proto.profile.side,
            height / count.max(1) as f32,
        )
    }

    fn new(src: &[[u8; 4]], metres: usize, height: f32) -> Self {
        let side = 4 * metres;
        let mut pixels = vec![[0.; 4]; side * side];
        let mut counts = vec![0usize; side * side];
        let bin = |i: usize| (i / FAR * side / FAR) * side + (i % FAR * side / FAR);
        for (i, &[r, g, b, a]) in src.iter().enumerate() {
            let j = bin(i);
            counts[j] += 1;
            let alpha = f32::from(a) / 255.;
            for (value, c) in pixels[j].iter_mut().zip([r, g, b, 1]) {
                *value += f32::from(c).powi(2) * alpha;
            }
        }
        for (pixel, count) in pixels.iter_mut().zip(counts) {
            for v in pixel {
                *v /= count as f32;
            }
        }
        // Green radiance relative to the local mean. Keep only bounded
        // contrast, so a single hole or bright tip never replaces the
        // average colour of the stand at a coarser sampling rate.
        let residual = src
            .iter()
            .enumerate()
            .map(|(i, &[_, g, _, a])| {
                let mean = pixels[bin(i)][1];
                let sample = f32::from(g).powi(2) * (f32::from(a) / 255.);
                (127. * (sample - mean) / (mean + 256.)).round() as i8
            })
            .collect();
        Self {
            side,
            pixels,
            residual,
            height,
        }
    }

    fn detail(&self, x: f32, z: f32, turn: usize) -> f32 {
        let scale = FAR as f32 / self.side as f32;
        let [col, row] = rotate((x * scale) as usize, (z * scale) as usize, FAR, turn);
        f32::from(self.residual[row * FAR + col]) / 128.
    }
    fn sample(&self, site: Site, x: usize, z: usize, turn: usize) -> [f32; 4] {
        if site.fill == 0 {
            return [0.; 4];
        }
        let [col, row] = rotate(x, z, self.side, turn);
        let [r, g, b, a] = self.pixels[row * self.side + col];
        let cover = f32::from(site.fill) / 255.;
        let vigour = f32::from(site.height) / 150.;
        // Higher stems shade their own lower leaves. The top projection
        // alone overrepresents bright heads and sunlit leaf tips.
        let depth = (self.height * vigour).clamp(0., 1.);
        let light = cover * (0.84 + 0.06 * vigour) / (1. + (0.66 + 1.75 * depth) * a);
        // A tall clump exposes its lower leaves between the thinned
        // ribbons. Let the existing distance-filtered ground carry part
        // of that layer. Scale premultiplied colour and opacity together.
        // a + k*a*(1-a) stays in [0,1] and cannot close a painted gap.
        let understorey = ((depth - 0.12) / 0.4).clamp(0., 1.) * cover;
        let gain = 1. + understorey * (1. - a);
        [r * light, g * light, b * light, a * cover].map(|v| v * gain)
    }
}

fn filter(tile: &[[[f32; 4]; 6]; 6], x: f32, z: f32) -> [u8; 4] {
    let u = (x + 0.5).clamp(0.5, 4.5);
    let v = (z + 0.5).clamp(0.5, 4.5);
    let (i, j) = (u as usize, v as usize);
    let (s, t) = (u - i as f32, v - j as f32);
    let [r, g, b, a]: [f32; 4] = std::array::from_fn(|c| {
        let row = |k: usize| tile[k][i][c] * (1. - s) + tile[k][i + 1][c] * s;
        row(j) * (1. - t) + row(j + 1) * t
    });
    if a <= 0. {
        return [0; 4];
    }
    let color = [r, g, b].map(|c| (c / a).sqrt().round() as u8);
    // Preserve gaps and excluded ground. Keep colour in transparent
    // border texels for the final bilinear texture lookup on the GPU.
    let center = tile[v.round() as usize][u.round() as usize][3];
    let opacity = if center == 0. {
        0
    } else {
        (a * 255.).round() as u8
    };
    [color[0], color[1], color[2], opacity]
}

fn pixels(x: usize, step: f32, n: usize) -> std::ops::Range<usize> {
    let edge = |v: usize| ((v as f32 / step - 0.5).ceil() as usize).min(n);
    edge(x)..edge(x + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_areas_have_no_colour_weight_and_holes_stay_open() {
        let mut src = vec![[255, 0, 0, 0]; FAR * FAR];
        for pair in src.as_chunks_mut::<2>().0 {
            pair[1] = [0, 160, 0, 255];
        }
        let footprint = Footprint::new(&src, 4, 0.4);
        let site = Site {
            kind: 0,
            fill: 255,
            height: 150,
        };
        let green = footprint.sample(site, 0, 0, 0);
        assert!((green[3] - 0.675).abs() < 1e-5);
        assert_eq!(green[0], 0.);
        let mut tile = [[green; 6]; 6];
        tile[1][1] = [0.; 4];
        let inside = filter(&tile, 0.75, 0.5);
        let edge = filter(&tile, 1.25, 0.5);
        let full = filter(&tile, 1.5, 0.5);
        assert_eq!(inside[3], 0);
        assert_eq!(inside[1], full[1]);
        assert_eq!(edge[1], full[1]);
        assert!(0 < edge[3] && edge[3] < full[3]);
    }

    #[test]
    fn tall_cover_fills_only_existing_clumps_without_changing_their_hue() {
        let mut source = vec![[80, 160, 40, 128]; FAR * FAR];
        let site = Site {
            kind: 0,
            height: 150,
            fill: 255,
        };
        let sample = |src: &[[u8; 4]], height, fill| {
            Footprint::new(src, 1, height).sample(Site { fill, ..site }, 0, 0, 0)
        };
        let turf = sample(&source, 0.056, 255);
        let tall = sample(&source, 0.9, 255);
        let edge = sample(&source, 0.9, 128);
        assert!((turf[3] - 128. / 255.).abs() < 1e-5);
        assert!(tall[3] > turf[3] && tall[3] < 1.);
        assert!(edge[3] > turf[3] * 0.5 && edge[3] < tall[3] * 0.51);
        assert_eq!(tall[1], 4. * tall[0]);
        assert_eq!(sample(&source, 0.9, 0), [0.; 4]);
        source.fill([80, 160, 40, 0]);
        assert_eq!(sample(&source, 0.9, 255), [0.; 4]);
        source.fill([80, 160, 40, 255]);
        assert_eq!(sample(&source, 0.9, 255)[3], 1.);
    }

    #[test]
    fn neighbouring_metres_meet_at_the_same_colour_and_coverage() {
        let mut a = [[[0.; 4]; 6]; 6];
        let mut b = a;
        for j in 0..6 {
            for i in 0..2 {
                let value = if i == 0 {
                    [2000., 0., 0., 0.2]
                } else {
                    [0., 4000., 0., 0.4]
                };
                a[j][i + 4] = value;
                b[j][i] = value;
            }
        }
        assert_eq!(filter(&a, 4., 2.1), filter(&b, 0., 2.1));
        let [red, green, _, alpha] = filter(&b, 0., 2.);
        assert_eq!([red, green, alpha], [58, 82, 77]);
    }

    #[test]
    fn a_rotated_three_metre_stand_keeps_its_coverage() {
        let src = vec![[170, 165, 46, 153]; FAR * FAR];
        let site = Site {
            kind: 0,
            height: 150,
            fill: 150,
        };
        let cover = 150. / 255.;
        for (height, gain) in [(0.1, 1.), (0.6, 1. + 0.4 * cover)] {
            for side in 1..=4 {
                let fp = Footprint::new(&src, side, height);
                for i in 0..4 * side {
                    let p = fp.sample(site, i, 0, 3);
                    assert!((p[3] - 0.6 * cover * gain).abs() < 0.00001);
                }
            }
        }
    }
}
