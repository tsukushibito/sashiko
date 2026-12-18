//! Sparse Y-up terrain edits. Inputs are in grid coordinates, elevations in metres.
use serde::{Deserialize, Serialize};

/// Sorted, unique lattice points with signed centimetre offsets. A single
/// lattice spans every patch so a seam has exactly one editable sample.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TerrainEdits(Vec<([i16; 2], i16)>);

impl TerrainEdits {
    /// Import a canonical lattice. Preserve strict ordering for binary search.
    pub fn from_samples(samples: Vec<([i16; 2], i16)>) -> Result<Self, &'static str> {
        let edits = Self(samples);
        if !edits.valid(usize::MAX, |_| true) {
            return Err("expected unique nonzero samples sorted by lattice address");
        }
        Ok(edits)
    }

    pub fn samples(&self) -> impl Iterator<Item = ([i16; 2], i16)> + '_ {
        self.0.iter().copied()
    }
    pub fn valid(&self, budget: usize, allowed: impl Fn([i16; 2]) -> bool) -> bool {
        self.0.len() <= budget
            && self.0.windows(2).all(|p| p[0].0 < p[1].0)
            && self.samples().all(|(point, d)| d != 0 && allowed(point))
    }
    pub fn offset(&self, point: [i16; 2]) -> f32 {
        self.0
            .binary_search_by_key(&point, |p| p.0)
            .map_or(0., |i| f32::from(self.0[i].1) * 0.01)
    }

    /// Sample along the same diagonal as HeightGrid.
    pub fn height(&self, [x, z]: [f32; 2], base: impl Fn([i16; 2]) -> f32) -> f32 {
        let a = x.floor();
        let b = z.floor();
        let (u, v) = (x - a, z - b);
        let sample = |x: f32, z: f32| {
            let p = [x as i16, z as i16];
            base(p) + self.offset(p)
        };
        let l = sample(a + 1., b);
        let r = sample(a, b + 1.);
        if u + v <= 1. {
            sample(a, b) * (1. - u - v) + l * u + r * v
        } else {
            sample(a + 1., b + 1.) * (u + v - 1.) + l * (1. - v) + r * (1. - u)
        }
    }

    /// Include one lattice sample on each side for normals that cross a patch edge.
    pub fn changed_in_patch(&self, other: &Self, origin: [i32; 2], cells: u16) -> bool {
        let inside = |&(point, _): &([i16; 2], i16)| {
            (0..2).all(|i| {
                (-1..=i64::from(cells) + 1).contains(&(i64::from(point[i]) - i64::from(origin[i])))
            })
        };
        self.samples()
            .filter(inside)
            .ne(other.samples().filter(inside))
    }
}
