use super::{PITCH, Sample, Site, TILE, mix, smooth};
use crate::landscape::render::geometry::{hash, unit};
use std::f32::consts::TAU;

impl Site {
    pub(super) fn moss(&self) -> Sample {
        if self.variant >= 12 {
            return self.sprigs();
        }
        let [x, y] = [self.x, self.y];
        let vigor = self.n(4.3 * x, 3.9 * y);
        let r = x.hypot(y);
        let edge = 0.70 - r + 0.32 * self.low + 0.19 * vigor + 0.17 * self.mid + 0.13 * self.grain;
        let vitality = smooth(0.48 + 0.47 * self.low + 0.28 * vigor + 0.19 * self.key.cos());
        let rim = smooth(1. - edge * 4.5);
        let root = mix([65., 55., 28.], [28., 49., 23.], vitality);
        let light = 0.91 + 0.22 * self.grain + 0.24 * self.mid - 0.24 * rim;
        Sample {
            rgb: root.map(|v| v * light),
            height: 0.76 * vigor + 0.55 * self.mid + 0.31 * self.grain - 0.52 * rim,
            rough: 0.86 + 0.076 * self.mid + 0.041 * self.grain,
            mask: smooth(edge * 24.) * smooth((0.993 - r) * 30.),
        }
    }

    fn sprigs(&self) -> Sample {
        let t = self.y * 0.5 + 0.5;
        let u = 11. * self.x;
        let mut cover = 0_f32;
        let mut light = 0_f32;
        // Sample the nearest three stems. Short pointed leaves rise in
        // alternating pairs along a bent, thinning central axis.
        for i in [u.round() - 1., u.round(), u.round() + 1.] {
            let a = self.n(15. * i, 6.);
            let b = self.n(11. * i, 9.);
            let h = t / (0.78 + 0.16 * a - 0.19 * self.x.abs());
            let x = u - i + 0.28 * a + 0.58 * b * h * h;
            let node = 5. * h - x.abs() * 0.72 + a + x.signum() * 0.21;
            let blade = (1. - 2. * (node - node.round()).abs()).powi(2);
            let width = (0.11 + 0.61 * blade + 0.14 * b) * (1. - 0.54 * h);
            let tip = smooth((width - x.abs()) * 7.) * smooth((1. - h) * 15.);
            cover = cover.max(tip);
            light = light.max(tip * (0.49 + 0.23 * blade + 0.29 * h + 0.12 * b));
        }
        let rgb = mix([45., 49., 20.], [111., 136., 48.], light * smooth(1.53 * t));
        Sample {
            rgb: rgb.map(|v| v * (0.87 + 0.16 * self.mid + 0.08 * self.grain)),
            height: light * 0.61 + 0.33 * self.mid,
            rough: 0.81 + 0.08 * self.grain,
            mask: cover * smooth((0.98 - self.x.abs()) * 20.) * smooth(t * 19.),
        }
    }
}

// Scatter individual growing tips in continuous coordinates. Regularly
// spaced rosettes resolve into a dot grid on large patches at grazing angles.
pub(super) fn shoots(tile: &mut [Sample], variant: u32) {
    let seed = hash(variant ^ 919);
    for i in 0..(860 + seed % 550) {
        let s = hash(seed ^ i);
        let center = |j| TILE as f32 * 0.5 + (unit(s ^ j) - 0.5) * 2. * PITCH;
        let (x, y) = (center(14), center(26));
        let vigor = tile[y as usize * TILE + x as usize].height;
        let tone = 0.63 + 0.46 * unit(s ^ 64) + 0.15 * vigor;
        let vigor_tint = 0.54 + 0.23 * vigor + 0.48 * (unit(s ^ 81) - 0.5);
        let tip = mix(
            [119., 102., 48.],
            [69., 101., 41.],
            vigor_tint.clamp(0., 1.),
        );
        let phase = TAU * unit(s ^ 76);
        for j in 0..(3 + s % 3) {
            let angle = phase + 2.40 * j as f32;
            let (sy, sx) = angle.sin_cos();
            let length = 1.36 + 2.03 * unit(s ^ (191 + j));
            let width = length * (0.21 + 0.19 * unit(s ^ (34 + j)));
            // All shoots are inside the gutter. Four texels cover the
            // longest leaf and its antialiased edge.
            for b in (y as usize - 4)..=(y as usize + 4) {
                for a in (x as usize - 4)..=(x as usize + 4) {
                    let dx = a as f32 + 0.5 - x;
                    let dy = b as f32 + 0.5 - y;
                    let t = (sx * dx + sy * dy) / length;
                    let u = (sy * dx - sx * dy) / width;
                    let w = 4. * t * (1. - t) - u * u;
                    if w > 0. {
                        let p = &mut tile[b * TILE + a];
                        let cover = smooth(w * 1.61);
                        p.rgb = mix(p.rgb, tip.map(|v| v * tone * (0.72 + 0.49 * t)), cover);
                        p.height += w * 0.52;
                        p.rough -= 0.042 * cover;
                    }
                }
            }
        }
    }
}
