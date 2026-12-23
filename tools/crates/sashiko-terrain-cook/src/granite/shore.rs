//! A shallow wet band above the river. Sample real water levels, independent
//! of the width of the brush that cut the channel or its geology tile.
use super::{Vec3, smooth};
use sashiko_terrain::TerrainSnapshot;

pub(super) const REACH: f32 = 1.4;

pub(super) fn moisture(bed: &TerrainSnapshot, p: Vec3, mut wet: f32) -> f32 {
    let grid = bed.grid();
    let [w, h] = grid.dimensions();
    let [cx, cz] = grid.lattice([p.x(), p.z()]).map(|u| u.round() as i32);
    // Bound the work for high resolution sources. Always sample the site
    // itself, including the partial stencil at a world edge.
    let step = (0.45 / grid.spacing()).round().max(1.) as i32;
    for j in -3..=3 {
        for i in -3..=3 {
            let at = [(cx + step * i) as usize, (cz + step * j) as usize];
            if at[0] >= w || at[1] >= h {
                continue;
            }
            let [x, z] = grid.world(at);
            let d2 = (x - p.x()).powi(2) + (z - p.z()).powi(2);
            if d2 >= REACH * REACH {
                continue;
            }
            let s = bed.vertex(at);
            if s.river_depth <= 0. {
                continue;
            }
            // The rock chart contributes the local variation above and
            // below the centre. The underlying catchment is a lower bound.
            let above = p.y() - (s.elevation + s.river_depth);
            let lateral = smooth((REACH - d2.sqrt()) / 1.08);
            let height = smooth((0.6 - above) / 0.48);
            wet = wet.max(0.92 * lateral * height);
        }
    }
    wet
}

#[cfg(test)]
mod tests {
    use super::*;
    use sashiko_terrain::{GridSpec, TerrainGrid, TerrainSample};

    #[test]
    fn wet_stones_follow_water_height_across_a_tile_boundary() {
        let g = TerrainGrid::try_from(GridSpec {
            origin: [0; 2],
            spacing_mm: 500,
            tiles: [2, 1],
            tile_cells: 4,
        })
        .unwrap();
        let river = |depth| {
            TerrainSnapshot::from_fn(g, 1, |[x, _]| {
                let mut s = TerrainSample::soil(0.);
                if x == 3 {
                    s.river_depth = depth;
                }
                s
            })
            .unwrap()
        };
        let full = river(1.);
        let test = |x, y| moisture(&full, Vec3::new(x, y, 0.), 0.15);
        assert!(test(2.1, 1.1) > 0.6);
        assert!(test(2.1, 1.1) > test(2.2, 1.1));
        assert!(test(2.1, 1.1) > test(2.1, 1.4));
        assert_eq!(test(2.1, 1.6), 0.15);
        assert_eq!(test(3., 1.), 0.15);
        assert_eq!(test(0., 0.), 0.15);
        assert_eq!(moisture(&river(0.4), Vec3::new(2.1, 1.1, 0.), 0.15), 0.15);
        assert_eq!(moisture(&river(0.), Vec3::new(1.5, 0., 0.), 0.15), 0.15);
        assert_eq!(moisture(&full, Vec3::new(1.5, 1., 0.), 0.99), 0.99);
    }
}
