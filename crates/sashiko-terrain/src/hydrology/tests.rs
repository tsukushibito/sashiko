use super::*;
use crate::{GridSpec, TerrainSample};

fn map(tiles: u16) -> HydrologyMap {
    let g = GridSpec {
        origin: [-16; 2],
        spacing_mm: 500,
        tile_cells: 32 / tiles,
        tiles: [tiles; 2],
    }
    .try_into()
    .unwrap();
    let s = TerrainSnapshot::from_fn(g, 0, |p| {
        let [x, z] = g.world(p);
        let r = x.hypot(z);
        let h = if r < 3. {
            r * 0.3
        } else if r < 4. {
            1.4
        } else {
            1. - 0.09 * r
        };
        TerrainSample::soil(h)
    })
    .unwrap();
    assert!(HydrologyMap::build(&s, 3).is_err());
    HydrologyMap::build(&s, 2).unwrap()
}

#[test]
fn flood_is_acyclic_and_the_outlets_cover_every_square_once() {
    let a = map(1);
    let b = map(4);
    assert_eq!(a.cells(), b.cells());
    assert_eq!(a.order(), b.order());
    let mut seen = vec![false; a.cells().len()];
    let mut area = 0.;
    for &i in a.order() {
        let i = i as usize;
        assert_eq!(a.index(a.center(i)), Some(i));
        let c = a.cells()[i];
        if let Some(j) = c.downstream {
            let j = j as usize;
            assert!(!seen[j] && j != i);
            assert_eq!(a.cells()[j].outlet, c.outlet);
            assert!(a.cells()[j].spill_m <= c.spill_m);
        } else {
            area += c.catchment_m2;
        }
        seen[i] = true;
    }
    assert!(seen.iter().all(|&v| v));
    assert_eq!(area, 16. * 16.);
}

#[test]
fn basin_level_inverts_storage_over_unequal_beds() {
    let map = map(4);
    let id = map.cells()[map.index([0., 0.]).unwrap()].basin.unwrap();
    let basin = &map.basins()[id as usize];
    assert!(basin.capacity_m3() > 2.);
    assert_ne!(map.cells()[basin.overflow_cell()].basin, Some(id));
    for fraction in [0., 0.02, 0.4, 1.0] {
        let v = basin.capacity_m3() * fraction;
        let level = basin.level_m(v);
        let measured = map
            .cells()
            .iter()
            .filter(|c| c.basin == Some(id))
            .map(|c| (level - c.elevation as f64).max(0.) * (map.cell_width() as f64).powi(2))
            .sum::<f64>();
        assert!((v - measured).abs() < 1e-9);
    }
}
