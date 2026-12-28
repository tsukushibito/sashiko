//! Coarse terrain extending the silhouette beyond the walkable grid.
//! Heights, not camera angles, are stored so all views share one relief.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainSurround {
    pub tint: [u8; 3],
    pub rings: Vec<TerrainRing>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainRing {
    /// Expansion on each of the four sides of the playable rectangle.
    pub offset_m: u16,
    /// Absolute elevations in metres, in the order returned by `xz`.
    pub heights_m: Vec<i16>,
}

impl TerrainRing {
    pub const SAMPLES: usize = 4 * 128;

    pub fn xz(grid: TerrainGrid, offset_m: u16, i: usize) -> [f32; 2] {
        const SIDE: usize = TerrainRing::SAMPLES / 4;
        let [lo, hi] = grid.bounds();
        let [l, t] = lo.map(|v| v - f32::from(offset_m));
        let [r, b] = hi.map(|v| v + f32::from(offset_m));
        let u = (i % SIDE) as f32 / SIDE as f32;
        match (i / SIDE) % 4 {
            0 => [l + (r - l) * u, t],
            1 => [r, t + (b - t) * u],
            2 => [r + (l - r) * u, b],
            _ => [l, b + (t - b) * u],
        }
    }
}

impl TerrainSurround {
    pub(super) fn valid(&self) -> bool {
        (1..=64).contains(&self.rings.len())
            && self.rings.iter().all(|r| {
                r.heights_m.len() == TerrainRing::SAMPLES && (1..=4096).contains(&r.offset_m)
            })
            && self.rings.windows(2).all(|w| w[0].offset_m < w[1].offset_m)
    }

    /// Cover the opposite outer corner even when viewing from the grid edge.
    pub fn view_distance(&self, grid: TerrainGrid) -> f32 {
        let [a, b] = grid.bounds();
        let r = self.rings.last().map_or(0., |s| f32::from(s.offset_m));
        (b[0] - a[0] + r).hypot(b[1] - a[1] + r) + 256.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outer_ring_is_closed_and_ordered() {
        let g = TerrainGrid::try_from(crate::GridSpec {
            origin: [-32, 0],
            spacing_mm: 1000,
            tile_cells: 32,
            tiles: [2, 1],
        })
        .unwrap();
        let n = TerrainRing::SAMPLES;
        let at = |i| TerrainRing::xz(g, 8, i);
        assert_eq!(at(0), [-40., -8.]);
        assert_eq!(at(n / 4), [40., -8.]);
        assert_eq!(at(n / 2), [40., 40.]);
        assert_eq!(at(3 * n / 4), [-40., 40.]);
        assert_eq!(at(n), at(0));
        let ring = |offset_m| TerrainRing {
            offset_m,
            heights_m: vec![65; n],
        };
        let mut s = TerrainSurround {
            tint: [60, 75, 40],
            rings: vec![ring(8), ring(16)],
        };
        assert!(s.valid());
        s.rings[1].offset_m = 8;
        assert!(!s.valid());
        s.rings[1].offset_m = 32;
        s.rings[0].heights_m.pop();
        assert!(!s.valid());
    }
}
