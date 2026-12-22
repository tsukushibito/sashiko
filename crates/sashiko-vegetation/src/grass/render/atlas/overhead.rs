//! Static light interception within a repeating stand, independent of which
//! strips the camera or the shadow pass happens to keep this frame.
use super::{MAX_STAND_SIDE, Part, Vec3};
use crate::grass::blade::{Axis, leaf_taper};

const CELLS: usize = 4; // per metre
const LAYERS: usize = 16;
const PITCH: usize = MAX_STAND_SIDE * CELLS;

pub(super) struct Overhead {
    side: usize,
    columns: [[f32; LAYERS]; PITCH * PITCH],
}

impl Overhead {
    pub(super) fn new(metres: usize, axes: &[Axis]) -> Self {
        let mut field = Self {
            side: metres * CELLS,
            columns: [[0.; LAYERS]; PITCH * PITCH],
        };
        // Integrate one side of the unthinned leaf ribbons. Silks, supporting
        // stems and LOD duplicates must not turn a flowering stand opaque.
        let widths = [0.125, 0.375, 0.625, 0.875].map(leaf_taper);
        for leaf in axes.iter().filter(|a| a.part == Part::Leaf) {
            let mut start = leaf.curve[0];
            for (n, taper) in widths.into_iter().enumerate() {
                let end = leaf.point((n + 1) as f32 * 0.25);
                let area = (end - start).length() * leaf.width * taper;
                let p = (start + end) * 0.5;
                let layer = Self::level(p.y()).round() as usize;
                for (i, weight) in field.neighbours(p) {
                    field.columns[i][layer] += weight * area * (CELLS * CELLS) as f32;
                }
                start = end;
            }
        }
        // A receiver within a layer sees half of it on average. Estimate
        // intercepted sky from the leaf area above, not from texture opacity.
        for column in &mut field.columns[..field.side * field.side] {
            let mut above = 0.;
            for value in column.iter_mut().rev() {
                let area = *value;
                *value = 1. - (-0.62 * (above + 0.5 * area)).exp();
                above += area;
            }
        }
        field
    }

    // Denser sampling in the first few centimetres for turf and lower nodes.
    fn level(y: f32) -> f32 {
        (y.max(0.).sqrt() * 8.).min((LAYERS - 1) as f32)
    }

    fn neighbours(&self, p: Vec3) -> [(usize, f32); 4] {
        let axis = |x: f32| {
            let v = x * CELLS as f32 + (self.side as f32 - 1.) * 0.5;
            let i = (v.floor() as i32).rem_euclid(self.side as i32) as usize;
            let f = v - v.floor();
            [(i, 1. - f), ((i + 1) % self.side, f)]
        };
        let x = axis(p.x());
        let z = axis(p.z());
        std::array::from_fn(|i| {
            let (u, a) = x[i % 2];
            let (v, b) = z[i / 2];
            (v * self.side + u, a * b)
        })
    }

    fn shade(&self, p: Vec3) -> f32 {
        let level = Self::level(p.y());
        let lo = level as usize;
        let hi = (lo + 1).min(LAYERS - 1);
        self.neighbours(p)
            .into_iter()
            .map(|(i, weight)| {
                let c = &self.columns[i];
                weight * (c[lo] + (c[hi] - c[lo]) * level.fract())
            })
            .sum::<f32>()
            .clamp(0., 1.)
    }

    // Seven intervals per endpoint. Avoid sampling the exact tip of
    // drooping leaves, which would darken their whole exposed arch.
    pub(super) fn endpoints(&self, axis: &Axis) -> u32 {
        let sample = |t| (7. * self.shade(axis.point(t))).round() as u32;
        sample(0.05) | (sample(0.82) << 3)
    }

    // The far record represents four blades and has room for one shared
    // value. Integrate the same metre that supplies its placement decision.
    pub(super) fn metre(&self, i: usize) -> u32 {
        let n = self.side / CELLS;
        let x = i % n * CELLS;
        let z = i / n * CELLS;
        let mut sum = 0.;
        for j in z..z + CELLS {
            for column in &self.columns[j * self.side + x..][..CELLS] {
                sum += column[0];
            }
        }
        (7. * sum / (CELLS * CELLS) as f32).round() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ribbon() -> Axis {
        Axis {
            curve: [-0.7, -0.5, -0.3].map(|x| Vec3::new(x, 0.5, -0.5)),
            side: Vec3::Z,
            width: 0.03,
            part: Part::Leaf,
            tile: 8,
            root: Vec3::ZERO,
            origin: Vec3::ZERO,
            plant: 0,
            seed: 0,
            fold: 0.,
            twist: 0.,
            damage: 0.,
            stiffness: 0.5,
            ambient: 1.,
            collar: None,
        }
    }

    #[test]
    fn cover_tracks_the_leaf_area_above_the_receiver() {
        let leaf = ribbon();
        let root = Vec3::new(-0.5, 0., -0.5);
        let sparse = Overhead::new(2, &[leaf]);
        let dense = Overhead::new(2, &[leaf; 80]);
        assert!(sparse.shade(root) > 0.);
        assert!(sparse.shade(root) < dense.shade(root));
        assert!(dense.shade(root) > dense.shade(leaf.point(0.5)));
        assert_eq!(dense.shade(root + Vec3::Y), 0.);
        assert!(dense.metre(0) > sparse.metre(0));
        assert_eq!(dense.metre(1), 0);
        let tall = Axis {
            curve: [root, root + Vec3::Y * 0.5, root + Vec3::Y],
            ..leaf
        };
        let pair = dense.endpoints(&tall);
        assert!(pair > 0 && pair < 8);
    }

    #[test]
    fn stand_edges_repeat_and_bloom_does_not_cast_a_solid_shadow() {
        let leaf = ribbon();
        let field = Overhead::new(1, &[leaf; 60]);
        let left = Vec3::new(-0.5, 0.02, -0.5);
        assert!(field.shade(left) > 0.);
        assert_eq!(field.shade(left), field.shade(left + Vec3::X + Vec3::Z));
        assert!(field.metre(0) <= 7);
        for part in [Part::Silk, Part::Stem, Part::Culm] {
            let open = Overhead::new(1, &[Axis { part, ..leaf }; 100]);
            assert_eq!(open.shade(left), 0.);
            assert_eq!(open.metre(0), 0);
        }
    }
}
