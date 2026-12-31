use super::{Sample, Site, mix, smooth};

// Greys and browns share a warm mineral base with the road. Give a few
// pieces a narrow quartz seam, some a fracture and others just quiet grit.
const STONE: [[f32; 3]; 8] = [
    [112., 104., 91.],
    [89., 84., 77.],
    [108., 91., 74.],
    [122., 115., 102.],
    [76., 74., 70.],
    [139., 126., 106.],
    [88., 84., 79.],
    [105., 99., 87.],
];

impl Site {
    pub(super) fn pebble(&self) -> Sample {
        let [x, y] = [self.x, self.y];
        let k = self.variant;
        let bands = y + (k as f32 * 2.1).cos() * x * 0.8 + 0.17 * self.low + 0.035 * self.mid;
        let layer = self.n(x * 2., bands * 13.);
        let tiny = self.n(x * 30. + 0.71 * self.mid, y * 33.);
        let crystal = smooth((tiny + 0.49 * self.grain - 0.55) * 4.);
        let pock = smooth((-self.grain - 0.39 * self.mid - 0.52) * 5.);
        let cut = (bands + 0.41 * (self.key * 2.).cos() + 0.018 * tiny).abs();
        let quartz = if k.is_multiple_of(5) {
            smooth((0.052 - 0.015 * self.grain - cut) * 36.)
        } else {
            0.
        };
        let crack = if k % 3 == 1 {
            smooth((0.029 - cut) * 49.) * smooth(1.2 - x + self.mid)
        } else {
            0.
        };
        let iron = smooth((self.mid - 0.75 * self.low + 0.41 * tiny - 0.48) * 2.5);
        let fleck = 0.39 * crystal - 0.41 * pock + 0.20 * self.grain;
        let rock = mix(STONE[k % 8], [144., 99., 58.], iron * 0.48);
        let tone = 0.88 + fleck + 0.26 * self.low + 0.21 * self.mid + 0.13 * layer - 0.48 * crack;
        // Soil and occlusion collect around the buried perimeter.
        let dirt = smooth(2.4 * (x.hypot(y) - 0.46 + 0.19 * self.mid + 0.073 * tiny));
        let mineral = mix(rock.map(|v| v * tone), [163., 157., 138.], quartz * 0.69);
        let rgb = mix(mineral, [94., 72., 51.], dirt * 0.74);
        Sample {
            rgb: rgb.map(|c| c * (1. - 0.49 * dirt)),
            height: 0.52 * self.low
                + 0.39 * self.mid
                + 0.22 * layer
                + 0.86 * fleck
                + 0.17 * tiny
                + 0.13 * quartz
                - 0.68 * crack,
            rough: 0.68 + 0.083 * self.mid + 0.12 * dirt - 0.15 * quartz + 0.055 * self.grain,
            mask: 1.,
        }
    }
}
