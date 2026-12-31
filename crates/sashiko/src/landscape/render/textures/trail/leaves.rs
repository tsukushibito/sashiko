use super::{Sample, Site, mix, smooth};

const LEAF: [[f32; 3]; 16] = [
    [92., 58., 34.],
    [86., 67., 39.],
    [145., 81., 33.],
    [63., 48., 34.],
    [149., 108., 59.],
    [103., 79., 37.],
    [80., 52., 31.],
    [95., 88., 41.],
    [112., 69., 32.],
    [163., 122., 61.],
    [67., 53., 39.],
    [135., 77., 31.],
    [72., 62., 34.],
    [116., 97., 53.],
    [144., 101., 42.],
    [63., 43., 27.],
];

impl Site {
    pub(super) fn leaf(&self) -> Sample {
        // Follow the centre rib from the petiole to an asymmetric tip.
        let k = self.variant;
        let v = (self.y + 0.75) / 1.70;
        let t = v.clamp(0., 1.);
        let curl = 0.061 * self.key.sin() * (self.y + 0.5).powi(2);
        let x = self.x - curl;
        let r = x.abs();
        let side = x.signum();
        let pairs = 6. + ((k + 3) % 5) as f32;
        let phase = t * pairs + 0.18 * side + 0.061 * self.low;
        let arch = 4. * t * (1. - t);
        // Wider just above the middle on konara oak. Smaller evergreen
        // leaves are smooth near the stalk, with teeth towards the tip.
        let vein_at = |r: f32| phase - r * (0.93 + 0.53 * t) - 0.22 * r * r;
        let shape = match k % 4 {
            0 => arch.powf(0.68) * (1.13 - 0.56 * t),
            1 => arch.powf(0.84) * (0.52 + 0.86 * t),
            2 => arch.powf(0.87) * (0.46 + 0.39 * t),
            _ => arch.sqrt() * (1.03 - 0.45 * t),
        };
        let at = (vein_at(shape) + 0.27).rem_euclid(1.);
        let tooth = if at < 0.27 {
            at / 0.27
        } else {
            (1. - at) / 0.73
        };
        let lobes = match k % 4 {
            0 => 0.095 * tooth * smooth(3.6 * (t - 0.31)),
            1 => 0.19 * tooth + 0.071 * (phase * 3.4).sin(),
            2 => 0.021 * tooth,
            _ => 0.055 * tooth,
        };
        let width = shape * (0.913 + lobes + 0.072 * self.low + 0.04 * self.mid);
        let decay = self.n(self.x * 6.4, self.y * 5.8) + 0.47 * self.mid + 0.22 * self.grain;
        let age = [0.26, 0.03, 0.67, 0.44][(k + k / 4) % 4];
        let chip = smooth((-decay - 0.76 + 0.38 * age) * 4.) * (0.14 + 0.39 * age);
        let edge = width - r - chip + 0.022 * self.grain;
        let hole = smooth((decay - 1.32 + age * 0.47) * 7.) * smooth((r - 0.11) * 12.);
        let stem = smooth((0.044 - 0.019 * t - r) * 46.)
            * smooth((self.y + 1.) * 37.)
            * smooth(8. * (0.19 - v));
        let silhouette = smooth(37. * edge) * smooth(63. * v) * smooth(64. * (1. - v));
        let main = smooth((0.046 - 0.026 * t - r) * 31.);
        let vein = vein_at(r);
        let distance = ((vein + 0.5).rem_euclid(1.) - 0.5).abs();
        let ribs = smooth((0.117 - distance) * 9.) * smooth(5. * (width + 0.08 - r));
        let fork = vein * 1.7 + 8.7 * r + 0.23 * self.mid;
        let capillary = smooth((0.18 - (fork - fork.round()).abs()) * 6.)
            * smooth((0.33 - distance) * 5.)
            * smooth(r * 9.);
        let margin = smooth(1. - edge * 9.);
        let pleat = (std::f32::consts::TAU * vein).sin() * smooth(r * 5.);
        let blotch = smooth((decay + 0.37 * self.low - 0.29) * 2.);
        let dry = mix(LEAF[k], [45., 35., 21.], blotch * 0.74);
        let pigment = mix(
            dry,
            [175., 123., 68.],
            0.46 * main + 0.21 * ribs + 0.19 * stem + 0.093 * capillary,
        );
        let value =
            0.925 + 0.31 * self.low + 0.20 * self.mid + 0.16 * self.grain + 0.068 * capillary
                - 0.38 * margin;
        Sample {
            rgb: pigment.map(|c| c * value),
            height: 0.61 * main
                + 0.21 * ribs
                + 0.32 * self.low
                + 0.23 * pleat
                + 0.2 * self.mid
                + 0.085 * capillary
                - 0.53 * margin
                - 0.09 * blotch,
            rough: 0.72 + 0.094 * self.low + 0.056 * self.grain + 0.046 * margin - 0.067 * main,
            mask: (silhouette * (1. - hole)).max(stem),
        }
    }
}
